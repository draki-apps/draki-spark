//! macOS `CGEventTap` preemptor for conflicting global shortcuts.

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use draki_plugin_global_hotkey::{HotkeyPressState, RawHotkeyEvent, Shortcut};

use super::keycodes::match_preempted_shortcut;
use super::lock_poison_safe;

const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_DEFAULT: u32 = 0;
const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;

type CGEventTapCallBack = unsafe extern "C" fn(
    proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventGetFlags(event: *mut c_void) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: *mut c_void);
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

struct TapCallbackState {
    preempted: Arc<Mutex<Vec<(u32, Shortcut)>>>,
    tx: flume::Sender<RawHotkeyEvent>,
    tap: AtomicPtr<c_void>,
    listen_only: bool,
}

unsafe extern "C" fn tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void {
    catch_unwind(AssertUnwindSafe(|| {
        if user_info.is_null() || event.is_null() {
            return event;
        }
        // SAFETY: `user_info` points to the Box allocated for this tap thread and stays valid
        // until `CFRunLoopRun` exits and the tap is released.
        let state = unsafe { &*(user_info as *const TapCallbackState) };
        if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
            let tap = state.tap.load(Ordering::Acquire);
            if !tap.is_null() {
                // SAFETY: `tap` is the live CFMachPort owned by this run loop.
                unsafe { CGEventTapEnable(tap, true) };
            }
            return event;
        }
        if event_type != K_CG_EVENT_KEY_DOWN {
            return event;
        }
        // SAFETY: `event` is a valid key-down CGEventRef passed by CoreGraphics.
        let (keycode, flags, autorepeat) = unsafe {
            (
                CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE),
                CGEventGetFlags(event),
                CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) != 0,
            )
        };
        let Ok(keycode) = u16::try_from(keycode) else {
            return event;
        };
        let matched = {
            let entries = lock_poison_safe(&state.preempted);
            match_preempted_shortcut(&entries, keycode, flags)
        };
        let Some(native_id) = matched else {
            return event;
        };
        if !autorepeat {
            let _ = state.tx.try_send(RawHotkeyEvent {
                native_id,
                state: HotkeyPressState::Pressed,
            });
        }
        if state.listen_only {
            event
        } else {
            // Returning NULL swallows the keystroke so macOS / the conflicting app never sees it.
            std::ptr::null_mut()
        }
    }))
    .unwrap_or(event)
}

struct SendPtr(*mut c_void);

// SAFETY: `CFRunLoopRef` is thread-safe for `CFRunLoopStop` and `CFRelease` once retained.
unsafe impl Send for SendPtr {}

pub(super) struct EventTapGuard {
    listen_only: bool,
    run_loop: AtomicPtr<c_void>,
    thread: Option<JoinHandle<()>>,
}

impl EventTapGuard {
    pub(super) fn start(
        preempted: Arc<Mutex<Vec<(u32, Shortcut)>>>,
        tx: flume::Sender<RawHotkeyEvent>,
    ) -> Option<Self> {
        let (ready_tx, ready_rx) = mpsc::channel::<Option<(SendPtr, bool)>>();
        let thread = std::thread::Builder::new()
            .name("spark-hotkey-tap".to_string())
            .spawn(move || run_event_tap_thread(preempted, tx, ready_tx))
            .ok()?;

        match ready_rx.recv().ok().flatten() {
            Some((SendPtr(rl), listen_only)) => Some(Self {
                listen_only,
                run_loop: AtomicPtr::new(rl),
                thread: Some(thread),
            }),
            None => {
                let _ = thread.join();
                None
            }
        }
    }

    pub(super) fn mode_label(&self) -> &'static str {
        if self.listen_only {
            "listen-only"
        } else {
            "active"
        }
    }
}

impl Drop for EventTapGuard {
    fn drop(&mut self) {
        let rl = self.run_loop.swap(std::ptr::null_mut(), Ordering::AcqRel);
        if !rl.is_null() {
            // SAFETY: `rl` was retained before being sent out of the tap thread.
            unsafe {
                CFRunLoopStop(rl);
                CFRelease(rl);
            }
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn run_event_tap_thread(
    preempted: Arc<Mutex<Vec<(u32, Shortcut)>>>,
    tx: flume::Sender<RawHotkeyEvent>,
    ready_tx: mpsc::Sender<Option<(SendPtr, bool)>>,
) {
    let mask = 1u64 << K_CG_EVENT_KEY_DOWN;
    let state = Box::new(TapCallbackState {
        preempted,
        tx,
        tap: AtomicPtr::new(std::ptr::null_mut()),
        listen_only: false,
    });
    let state_ptr = Box::into_raw(state);

    // SAFETY: `state_ptr` stays alive until after `CFRunLoopRun` returns below.
    let (tap, listen_only) = unsafe {
        let active = CGEventTapCreate(
            K_CG_SESSION_EVENT_TAP,
            K_CG_HEAD_INSERT_EVENT_TAP,
            K_CG_EVENT_TAP_OPTION_DEFAULT,
            mask,
            tap_callback,
            state_ptr.cast(),
        );
        if !active.is_null() {
            (active, false)
        } else {
            (*state_ptr).listen_only = true;
            let passive = CGEventTapCreate(
                K_CG_SESSION_EVENT_TAP,
                K_CG_HEAD_INSERT_EVENT_TAP,
                K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                mask,
                tap_callback,
                state_ptr.cast(),
            );
            (passive, true)
        }
    };

    if tap.is_null() {
        let _ = ready_tx.send(None);
        // SAFETY: Tap creation failed, so no callback can ever read `state_ptr`.
        unsafe { drop(Box::from_raw(state_ptr)) };
        return;
    }

    // SAFETY: `tap` is a valid non-null CFMachPort owned by this thread.
    unsafe {
        (*state_ptr).tap.store(tap, Ordering::Release);
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
        if source.is_null() {
            CFRelease(tap);
            let _ = ready_tx.send(None);
            drop(Box::from_raw(state_ptr));
            return;
        }
        let run_loop = CFRunLoopGetCurrent();
        CFRetain(run_loop);
        CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        let _ = ready_tx.send(Some((SendPtr(run_loop), listen_only)));

        CFRunLoopRun();

        CGEventTapEnable(tap, false);
        CFRelease(source);
        CFRelease(tap);
        drop(Box::from_raw(state_ptr));
    }
}
