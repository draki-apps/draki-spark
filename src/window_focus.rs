//! Hide Spark when its panel loses OS focus, without quitting the process.
//!
//! `draki-gpui-core` listens to GPUI activation, but `boot.rs` only dispatches
//! `SystemEvent::WindowFocused { window_id }` when `window.is_window_active()`
//! is already true. The event has no `focused` flag, so a blur never reaches
//! plugins or `on_event`. GPUI's own macOS backend updates that flag from
//! `windowDidBecomeKey` / `windowDidResignKey` (`on_active_status_change`).
//! Spark subscribes to those same notifications from `on_window_ready`, which
//! survives codegen. The primary window's GPUI activation observer also calls
//! [`on_window_activation`] when that generated hook is present; both paths
//! share this state machine and a second blur is a no-op.
//!
//! In-window GPUI modals (Settings, Onboarding) do not resign the OS key
//! window, so they do not hide the panel.
//!
//! On macOS, the primary panel is also removed from the Dock, `Cmd+Tab`,
//! Mission Control, and window cycling after GPUI finishes launching. That
//! runs from [`watch_window`], which is too late for GPUI to put the app back
//! on `NSApplicationActivationPolicyRegular`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::runtime_bridge;

/// Ignore blur briefly after a summon. macOS can deliver a transitional
/// resign while the panel is being ordered front and made key.
const SUMMON_FOCUS_GUARD: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub enum FocusDecision {
    Ignore,
    Hide,
}

#[derive(Debug)]
pub struct FocusHideController {
    enabled: bool,
    /// True after the panel has actually been key since the last hide.
    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    latched: bool,
    hidden: bool,
    guard_until: Option<Instant>,
}

impl FocusHideController {
    pub const fn new(enabled: bool) -> Self {
        Self {
            enabled,
            latched: false,
            hidden: false,
            guard_until: None,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Arm the post-summon guard. Does not clear [`Self::latched`]: a panel
    /// that is already key may not receive another become-key event, and must
    /// still hide on a later real blur once the guard expires.
    pub fn note_summon(&mut self, at: Instant) {
        self.hidden = false;
        self.guard_until = Some(at + SUMMON_FOCUS_GUARD);
    }

    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    pub fn on_activation(&mut self, focused: bool, at: Instant) -> FocusDecision {
        if !self.enabled {
            return FocusDecision::Ignore;
        }
        if focused {
            self.latched = true;
            self.hidden = false;
            return FocusDecision::Ignore;
        }
        if self.hidden || !self.latched {
            return FocusDecision::Ignore;
        }
        if self.guard_until.is_some_and(|until| at < until) {
            return FocusDecision::Ignore;
        }
        self.hidden = true;
        FocusDecision::Hide
    }
}

fn controller() -> std::sync::MutexGuard<'static, FocusHideController> {
    static CONTROLLER: Mutex<FocusHideController> = Mutex::new(FocusHideController::new(true));
    CONTROLLER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set_auto_hide_enabled(enabled: bool) {
    controller().set_enabled(enabled);
}

/// `NSWindowCollectionBehavior` (`NSUInteger`).
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const MOVE_TO_ACTIVE_SPACE: usize = 1 << 1;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const MANAGED: usize = 1 << 2;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const TRANSIENT: usize = 1 << 3;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const STATIONARY: usize = 1 << 4;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const PARTICIPATES_IN_CYCLE: usize = 1 << 5;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const IGNORES_CYCLE: usize = 1 << 6;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_PRIMARY: usize = 1 << 7;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_NONE: usize = 1 << 9;

/// Pairs AppKit treats as mutually exclusive. Leaving any of these set next to
/// the switcher-exclusion bits makes `setCollectionBehavior:` raise
/// `NSInvalidArgumentException`.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const CONFLICTING_COLLECTION_BEHAVIOR: usize = MOVE_TO_ACTIVE_SPACE
    | MANAGED
    | STATIONARY
    | PARTICIPATES_IN_CYCLE
    | FULL_SCREEN_PRIMARY
    | FULL_SCREEN_NONE;

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const SWITCHER_EXCLUDED_COLLECTION_BEHAVIOR: usize =
    CAN_JOIN_ALL_SPACES | TRANSIENT | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY;

fn switcher_exclusion() -> std::sync::MutexGuard<'static, bool> {
    static ENABLED: Mutex<bool> = Mutex::new(true);
    ENABLED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Drop the primary panel from the Dock, Cmd+Tab, Mission Control, and
/// Cmd+` / AltTab cycling. Disabled for headless and devtools launches.
pub fn set_exclude_from_switcher(enabled: bool) {
    *switcher_exclusion() = enabled;
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn exclude_from_switcher_enabled() -> bool {
    *switcher_exclusion()
}

/// Keep join-all-spaces and fullscreen-auxiliary, add transient + ignores-cycle,
/// and clear the mutually exclusive bits those flags conflict with.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn collection_behavior_excluding_switcher(current: usize) -> usize {
    (current & !CONFLICTING_COLLECTION_BEHAVIOR) | SWITCHER_EXCLUDED_COLLECTION_BEHAVIOR
}

pub fn note_launcher_shown() {
    controller().note_summon(Instant::now());
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn on_window_activation(focused: bool) {
    on_window_activation_with_key_class(focused, current_key_window_class());
}

fn auto_hide_deadline() -> std::sync::MutexGuard<'static, Option<Instant>> {
    static DEADLINE: Mutex<Option<Instant>> = Mutex::new(None);
    DEADLINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ignore blur until `duration` elapses. Dock and Finder restarts resign key
/// without the user leaving Spark; the panel must stay up across that gap.
pub fn suppress_auto_hide_for(duration: Duration) {
    let until = Instant::now() + duration;
    let mut deadline = auto_hide_deadline();
    let next = match *deadline {
        Some(existing) if existing > until => existing,
        _ => until,
    };
    *deadline = Some(next);
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn auto_hide_suppressed(at: Instant) -> bool {
    auto_hide_deadline().is_some_and(|until| at < until)
}

#[cfg(test)]
fn set_auto_hide_deadline_for_test(deadline: Option<Instant>) {
    *auto_hide_deadline() = deadline;
}

#[cfg(test)]
fn prepare_latched_window_for_test() {
    let mut focus = controller();
    focus.enabled = true;
    focus.latched = true;
    focus.hidden = false;
    focus.guard_until = Some(Instant::now() - Duration::from_millis(5));
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn on_window_activation_with_key_class(focused: bool, key_class: Option<String>) {
    if !focused && blur_while_quick_look(key_class.as_deref()) {
        note_quick_look_opened();
        return;
    }
    if !focused && auto_hide_suppressed(Instant::now()) {
        return;
    }
    let decision = controller().on_activation(focused, Instant::now());
    if decision == FocusDecision::Hide {
        runtime_bridge::hide_launcher();
    }
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn current_key_window_class() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        macos::key_window_class()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn blur_while_quick_look(key_class: Option<&str>) -> bool {
    key_class.is_some_and(is_quick_look_panel_class)
}

fn is_quick_look_panel_class(name: &str) -> bool {
    name.contains("QLPreviewPanel")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
enum QuickLookCloseAction {
    Refocus,
    Hide,
    Ignore,
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn quick_look_close_action(
    suppress_refocus: bool,
    app_active: bool,
    key_class: Option<&str>,
    spark_is_key: bool,
) -> QuickLookCloseAction {
    if suppress_refocus || spark_is_key {
        return QuickLookCloseAction::Ignore;
    }
    if !app_active {
        return QuickLookCloseAction::Hide;
    }
    if key_class.is_none() || key_class.is_some_and(is_quick_look_panel_class) {
        return QuickLookCloseAction::Refocus;
    }
    QuickLookCloseAction::Hide
}

static QUICK_LOOK_OPEN: AtomicBool = AtomicBool::new(false);
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static SUPPRESS_QUICK_LOOK_REFOCUS: AtomicBool = AtomicBool::new(false);

/// Records that Quick Look took the key window so a resign is not treated as a blur.
pub fn note_quick_look_opened() {
    QUICK_LOOK_OPEN.store(true, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn note_quick_look_closed() {
    QUICK_LOOK_OPEN.store(false, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn suppress_quick_look_refocus() {
    SUPPRESS_QUICK_LOOK_REFOCUS.store(true, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn take_quick_look_suppress() -> bool {
    SUPPRESS_QUICK_LOOK_REFOCUS.swap(false, Ordering::SeqCst)
}

/// Closes a visible shared Quick Look panel before Spark hides, so it cannot float alone.
pub fn dismiss_quick_look_panel() {
    #[cfg(target_os = "macos")]
    macos::close_visible_quick_look();
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn handle_quick_look_panel_closed() {
    #[cfg(target_os = "macos")]
    {
        static CLOSING: AtomicBool = AtomicBool::new(false);
        if CLOSING.swap(true, Ordering::SeqCst) {
            let _ = take_quick_look_suppress();
            return;
        }
        let (app_active, key_class, spark_is_key) = macos::quick_look_close_context();
        let action = quick_look_close_action(
            take_quick_look_suppress(),
            app_active,
            key_class.as_deref(),
            spark_is_key,
        );
        note_quick_look_closed();
        match action {
            QuickLookCloseAction::Ignore => {}
            QuickLookCloseAction::Refocus => macos::refocus_spark_window(),
            QuickLookCloseAction::Hide => on_window_activation_with_key_class(false, None),
        }
        CLOSING.store(false, Ordering::SeqCst);
    }
}

/// Frontmost application captured before Spark activates its own panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmostApp {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

/// Bundle id and localized name of the current frontmost app.
///
/// Hotkey callbacks arrive off the main thread. AppKit is read on the main queue,
/// synchronously, so Spark can capture Finder before [`crate::runtime_bridge::show_launcher`]
/// activates its own panel.
pub fn frontmost_app_info() -> Option<(Option<String>, Option<String>)> {
    frontmost_app_identity().map(|app| (app.bundle_id, app.name))
}

/// Pid, bundle id, and localized name of the current frontmost app.
///
/// Reads `processIdentifier` on `NSRunningApplication`. Returns `None` off the main
/// thread during unit tests so the harness does not hop onto the main queue.
pub fn frontmost_app_identity() -> Option<FrontmostApp> {
    #[cfg(target_os = "macos")]
    {
        macos::frontmost_app_identity()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Drops Spark's own process so a summon records the previously focused app.
pub fn external_frontmost(app: Option<FrontmostApp>, self_pid: i32) -> Option<FrontmostApp> {
    app.filter(|app| app.pid != self_pid)
}

/// [`frontmost_app_identity`] with this process filtered out.
pub fn external_frontmost_app() -> Option<FrontmostApp> {
    external_frontmost(frontmost_app_identity(), std::process::id() as i32)
}

/// Finder is the front app when the bundle id matches, or when only the name is known.
pub fn is_finder_frontmost(bundle_id: Option<&str>, name: Option<&str>) -> bool {
    if bundle_id == Some("com.apple.finder") {
        return true;
    }
    let bundle_missing = bundle_id.map(str::is_empty).unwrap_or(true);
    bundle_missing && name == Some("Finder")
}

/// Subscribe the primary panel to OS key-window changes. Headless handles and
/// non-macOS targets are ignored.
pub fn watch_window(window: &draki_runtime::WindowHandleRef<'_>) {
    #[cfg(target_os = "macos")]
    {
        if window.window_id() != draki_runtime::PRIMARY_WINDOW_LABEL {
            return;
        }
        let exclude_from_switcher = exclude_from_switcher_enabled();
        macos::install(window, exclude_from_switcher);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{c_char, c_void};
    use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

    static SPARK_WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

    use raw_window_handle::RawWindowHandle;

    use super::on_window_activation;

    #[cfg(target_arch = "aarch64")]
    type ObjcBool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type ObjcBool = i8;

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_allocateClassPair(
            superclass: *mut c_void,
            name: *const c_char,
            extra_bytes: usize,
        ) -> *mut c_void;
        fn objc_registerClassPair(cls: *mut c_void);
        fn class_addMethod(
            cls: *mut c_void,
            name: *const c_void,
            imp: *const c_void,
            types: *const c_char,
        ) -> ObjcBool;
        fn objc_msgSend();
        fn object_getClassName(obj: *mut c_void) -> *const c_char;
    }

    unsafe extern "C" fn on_resign(_: *mut c_void, _: *const c_void, _: *mut c_void) {
        on_window_activation(false);
    }

    unsafe extern "C" fn on_become(_: *mut c_void, _: *const c_void, _: *mut c_void) {
        on_window_activation(true);
    }

    unsafe extern "C" fn on_quick_look_close(
        _: *mut c_void,
        _: *const c_void,
        notification: *mut c_void,
    ) {
        unsafe {
            if notification.is_null() {
                return;
            }
            let window = send0(notification, selector(c"object"));
            let Some(name) = class_name(window) else {
                return;
            };
            if !super::is_quick_look_panel_class(&name) {
                return;
            }
        }
        super::handle_quick_look_panel_closed();
    }

    unsafe fn send0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn send1(recv: *mut c_void, sel: *const c_void, arg: *const c_void) -> *mut c_void {
        unsafe {
            type Msg =
                unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, arg)
        }
    }

    unsafe fn send4(
        recv: *mut c_void,
        sel: *const c_void,
        a: *mut c_void,
        b: *const c_void,
        c: *mut c_void,
        d: *mut c_void,
    ) {
        unsafe {
            type Msg = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *mut c_void,
                *const c_void,
                *mut c_void,
                *mut c_void,
            );
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, a, b, c, d);
        }
    }

    unsafe fn selector(name: &std::ffi::CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn ns_string(text: &std::ffi::CStr) -> *mut c_void {
        unsafe {
            let cls = objc_getClass(c"NSString".as_ptr());
            let allocated = send0(cls, selector(c"alloc"));
            send1(
                allocated,
                selector(c"initWithUTF8String:"),
                text.as_ptr().cast(),
            )
        }
    }

    unsafe fn observer_class() -> *mut c_void {
        unsafe {
            let name = c"SparkLauncherFocusObserver";
            let existing = objc_getClass(name.as_ptr());
            if !existing.is_null() {
                return existing;
            }
            let superclass = objc_getClass(c"NSObject".as_ptr());
            let cls = objc_allocateClassPair(superclass, name.as_ptr(), 0);
            if cls.is_null() {
                return cls;
            }
            let encoding = c"v@:@".as_ptr();
            class_addMethod(
                cls,
                selector(c"windowDidResignKey:"),
                on_resign as *const c_void,
                encoding,
            );
            class_addMethod(
                cls,
                selector(c"windowDidBecomeKey:"),
                on_become as *const c_void,
                encoding,
            );
            class_addMethod(
                cls,
                selector(c"windowWillClose:"),
                on_quick_look_close as *const c_void,
                encoding,
            );
            objc_registerClassPair(cls);
            cls
        }
    }

    pub(super) fn install(
        window: &draki_runtime::WindowHandleRef<'_>,
        exclude_from_switcher: bool,
    ) {
        static INSTALLED: AtomicBool = AtomicBool::new(false);
        static OBSERVER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
        if INSTALLED.load(Ordering::SeqCst) {
            return;
        }
        let Some(raw) = window.raw_window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(handle) = raw else {
            return;
        };
        if INSTALLED.swap(true, Ordering::SeqCst) {
            return;
        }
        let installed = unsafe { install_view(handle.ns_view.as_ptr(), exclude_from_switcher) };
        if installed.is_null() {
            INSTALLED.store(false, Ordering::SeqCst);
            eprintln!("spark: focus monitor was not installed");
            return;
        }
        OBSERVER.store(installed, Ordering::SeqCst);
    }

    /// `NSApplicationActivationPolicyAccessory`.
    const ACTIVATION_POLICY_ACCESSORY: isize = 1;

    fn objc_yes() -> ObjcBool {
        #[cfg(target_arch = "aarch64")]
        {
            true
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            1i8
        }
    }

    unsafe fn send_activation_policy(
        recv: *mut c_void,
        sel: *const c_void,
        policy: isize,
    ) -> ObjcBool {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, isize) -> ObjcBool;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, policy)
        }
    }

    unsafe fn collection_behavior(recv: *mut c_void, sel: *const c_void) -> usize {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn set_collection_behavior(recv: *mut c_void, sel: *const c_void, behavior: usize) {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, usize);
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, behavior);
        }
    }

    unsafe fn set_excluded_from_windows_menu(
        recv: *mut c_void,
        sel: *const c_void,
        excluded: ObjcBool,
    ) {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, ObjcBool);
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, excluded);
        }
    }

    /// Called only from [`super::watch_window`], after GPUI's
    /// `did_finish_launching` has already forced `ActivationPolicy::Regular`.
    unsafe fn exclude_from_switchers(ns_window: *mut c_void) {
        unsafe {
            let app = send0(
                objc_getClass(c"NSApplication".as_ptr()),
                selector(c"sharedApplication"),
            );
            if !app.is_null() {
                let _accepted = send_activation_policy(
                    app,
                    selector(c"setActivationPolicy:"),
                    ACTIVATION_POLICY_ACCESSORY,
                );
            }
            let current = collection_behavior(ns_window, selector(c"collectionBehavior"));
            let behavior = super::collection_behavior_excluding_switcher(current);
            set_collection_behavior(ns_window, selector(c"setCollectionBehavior:"), behavior);
            set_excluded_from_windows_menu(
                ns_window,
                selector(c"setExcludedFromWindowsMenu:"),
                objc_yes(),
            );
        }
    }

    unsafe fn install_view(ns_view: *mut c_void, exclude_from_switcher: bool) -> *mut c_void {
        unsafe {
            if ns_view.is_null() {
                return std::ptr::null_mut();
            }
            let ns_window = send0(ns_view, selector(c"window"));
            if ns_window.is_null() {
                return std::ptr::null_mut();
            }
            SPARK_WINDOW.store(ns_window, Ordering::SeqCst);
            if exclude_from_switcher {
                exclude_from_switchers(ns_window);
            }
            let cls = observer_class();
            if cls.is_null() {
                return std::ptr::null_mut();
            }
            let observer = send0(send0(cls, selector(c"alloc")), selector(c"init"));
            if observer.is_null() {
                return std::ptr::null_mut();
            }
            let center = send0(
                objc_getClass(c"NSNotificationCenter".as_ptr()),
                selector(c"defaultCenter"),
            );
            if center.is_null() {
                return std::ptr::null_mut();
            }
            send4(
                center,
                selector(c"addObserver:selector:name:object:"),
                observer,
                selector(c"windowDidResignKey:"),
                ns_string(c"NSWindowDidResignKeyNotification"),
                ns_window,
            );
            send4(
                center,
                selector(c"addObserver:selector:name:object:"),
                observer,
                selector(c"windowDidBecomeKey:"),
                ns_string(c"NSWindowDidBecomeKeyNotification"),
                ns_window,
            );
            send4(
                center,
                selector(c"addObserver:selector:name:object:"),
                observer,
                selector(c"windowWillClose:"),
                ns_string(c"NSWindowWillCloseNotification"),
                std::ptr::null_mut(),
            );
            observer
        }
    }

    pub(super) fn key_window_class() -> Option<String> {
        unsafe {
            if pthread_main_np() == 0 {
                return None;
            }
            let app = shared_application();
            if app.is_null() {
                return None;
            }
            class_name(send0(app, selector(c"keyWindow")))
        }
    }

    pub(super) fn quick_look_close_context() -> (bool, Option<String>, bool) {
        unsafe {
            if pthread_main_np() == 0 {
                return (true, None, false);
            }
            let app = shared_application();
            if app.is_null() {
                return (false, None, false);
            }
            let active = send0_bool(app, selector(c"isActive"));
            let key = send0(app, selector(c"keyWindow"));
            let spark = SPARK_WINDOW.load(Ordering::SeqCst);
            let spark_is_key = !key.is_null() && key == spark;
            (active, class_name(key), spark_is_key)
        }
    }

    pub(super) fn refocus_spark_window() {
        unsafe {
            if pthread_main_np() == 0 {
                return;
            }
            let window = SPARK_WINDOW.load(Ordering::SeqCst);
            if window.is_null() {
                return;
            }
            let _: *mut c_void =
                send1(window, selector(c"makeKeyAndOrderFront:"), std::ptr::null());
        }
        on_window_activation(true);
    }

    pub(super) fn close_visible_quick_look() {
        unsafe {
            if pthread_main_np() == 0 {
                return;
            }
            let class = quick_look_panel_class();
            if class.is_null() || !send0_bool(class, selector(c"sharedPreviewPanelExists")) {
                return;
            }
            let panel = send0(class, selector(c"sharedPreviewPanel"));
            if panel.is_null() || !send0_bool(panel, selector(c"isVisible")) {
                return;
            }
            super::suppress_quick_look_refocus();
            let _: *mut c_void = send1(panel, selector(c"orderOut:"), std::ptr::null());
        }
    }

    fn shared_application() -> *mut c_void {
        unsafe {
            send0(
                objc_getClass(c"NSApplication".as_ptr()),
                selector(c"sharedApplication"),
            )
        }
    }

    fn class_name(obj: *mut c_void) -> Option<String> {
        unsafe {
            if obj.is_null() {
                return None;
            }
            let ptr = object_getClassName(obj);
            if ptr.is_null() {
                return None;
            }
            Some(std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned())
        }
    }

    unsafe fn send0_bool(recv: *mut c_void, sel: *const c_void) -> bool {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> ObjcBool;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            let value = msg(recv, sel);
            #[cfg(target_arch = "aarch64")]
            {
                value
            }
            #[cfg(not(target_arch = "aarch64"))]
            {
                value != 0
            }
        }
    }

    fn quick_look_panel_class() -> *mut c_void {
        static CLASS: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
        let cached = CLASS.load(Ordering::SeqCst);
        if !cached.is_null() {
            return cached;
        }
        unsafe {
            if pthread_main_np() == 0 {
                return std::ptr::null_mut();
            }
            let bundle_cls = objc_getClass(c"NSBundle".as_ptr());
            let path = ns_string(c"/System/Library/Frameworks/QuickLookUI.framework");
            let bundle = send1(bundle_cls, selector(c"bundleWithPath:"), path);
            if bundle.is_null() {
                return std::ptr::null_mut();
            }
            let _loaded = send0_bool(bundle, selector(c"load"));
            let name = ns_string(c"QLPreviewPanel");
            let class = send1(bundle, selector(c"classNamed:"), name);
            if !class.is_null() {
                CLASS.store(class, Ordering::SeqCst);
            }
            class
        }
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn pthread_main_np() -> i32;
        #[cfg_attr(test, allow(dead_code))]
        static _dispatch_main_q: c_void;
        #[cfg_attr(test, allow(dead_code))]
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    pub(super) fn frontmost_app_identity() -> Option<super::FrontmostApp> {
        unsafe {
            if pthread_main_np() != 0 {
                return read_frontmost_app();
            }
        }
        // Cargo test workers do not own the main queue. Hopping there deadlocks the harness.
        #[cfg(test)]
        {
            None
        }
        #[cfg(not(test))]
        unsafe {
            let mut slot: Option<super::FrontmostApp> = None;
            let slot_ptr: *mut Option<super::FrontmostApp> = &mut slot;
            let queue = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_sync_f(queue, slot_ptr.cast(), read_frontmost_on_main);
            slot
        }
    }

    #[cfg_attr(test, allow(dead_code))]
    unsafe extern "C" fn read_frontmost_on_main(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        unsafe {
            let slot = &mut *context.cast::<Option<super::FrontmostApp>>();
            *slot = read_frontmost_app();
        }
    }

    unsafe fn read_frontmost_app() -> Option<super::FrontmostApp> {
        unsafe {
            let workspace = send0(
                objc_getClass(c"NSWorkspace".as_ptr()),
                selector(c"sharedWorkspace"),
            );
            if workspace.is_null() {
                return None;
            }
            let app = send0(workspace, selector(c"frontmostApplication"));
            if app.is_null() {
                return None;
            }
            let pid = send0_isize(app, selector(c"processIdentifier"));
            let pid = i32::try_from(pid).unwrap_or(0);
            let bundle = nonempty(ns_string_utf8(send0(app, selector(c"bundleIdentifier"))));
            let name = nonempty(ns_string_utf8(send0(app, selector(c"localizedName"))));
            if pid <= 0 && bundle.is_none() && name.is_none() {
                None
            } else {
                Some(super::FrontmostApp {
                    pid,
                    bundle_id: bundle,
                    name,
                })
            }
        }
    }

    unsafe fn send0_isize(recv: *mut c_void, sel: *const c_void) -> isize {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn ns_string_utf8(value: *mut c_void) -> Option<String> {
        unsafe {
            if value.is_null() {
                return None;
            }
            let ptr = send0(value, selector(c"UTF8String")) as *const c_char;
            if ptr.is_null() {
                return None;
            }
            Some(std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned())
        }
    }

    fn nonempty(value: Option<String>) -> Option<String> {
        value.filter(|text| !text.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct WindowFocusTestGuard {
        _launcher: std::sync::MutexGuard<'static, ()>,
        exclude: bool,
        enabled: bool,
        latched: bool,
        hidden: bool,
        guard_until: Option<Instant>,
        quick_look: bool,
        deadline: Option<Instant>,
    }

    impl WindowFocusTestGuard {
        fn acquire() -> Self {
            let launcher = runtime_bridge::launcher_test_guard();
            let focus = super::controller();
            let enabled = focus.enabled;
            let latched = focus.latched;
            let hidden = focus.hidden;
            let guard_until = focus.guard_until;
            drop(focus);
            Self {
                _launcher: launcher,
                exclude: super::exclude_from_switcher_enabled(),
                enabled,
                latched,
                hidden,
                guard_until,
                quick_look: super::QUICK_LOOK_OPEN.load(std::sync::atomic::Ordering::SeqCst),
                deadline: *super::auto_hide_deadline(),
            }
        }
    }

    impl Drop for WindowFocusTestGuard {
        fn drop(&mut self) {
            super::set_exclude_from_switcher(self.exclude);
            {
                let mut focus = super::controller();
                focus.enabled = self.enabled;
                focus.latched = self.latched;
                focus.hidden = self.hidden;
                focus.guard_until = self.guard_until;
            }
            super::QUICK_LOOK_OPEN.store(self.quick_look, std::sync::atomic::Ordering::SeqCst);
            super::set_auto_hide_deadline_for_test(self.deadline);
        }
    }

    struct Launcher {
        focus: FocusHideController,
        visible: bool,
        hides: u32,
    }

    impl Launcher {
        fn new(enabled: bool) -> Self {
            Self {
                focus: FocusHideController::new(enabled),
                visible: true,
                hides: 0,
            }
        }

        fn summon(&mut self, at: Instant) {
            self.visible = true;
            self.focus.note_summon(at);
        }

        fn activation(&mut self, focused: bool, at: Instant) -> FocusDecision {
            let decision = self.focus.on_activation(focused, at);
            if decision == FocusDecision::Hide {
                self.visible = false;
                self.hides += 1;
            }
            decision
        }
    }

    fn ms(base: Instant, millis: u64) -> Instant {
        base + Duration::from_millis(millis)
    }

    #[test]
    fn summon_guard_is_inside_the_requested_window() {
        assert!(SUMMON_FOCUS_GUARD >= Duration::from_millis(250));
        assert!(SUMMON_FOCUS_GUARD <= Duration::from_millis(350));
    }

    #[test]
    fn initial_inactive_blur_does_not_hide() {
        let base = Instant::now();
        let mut launcher = Launcher::new(true);

        assert_eq!(launcher.activation(false, base), FocusDecision::Ignore);
        assert_eq!(
            launcher.activation(false, ms(base, 5_000)),
            FocusDecision::Ignore
        );
        assert!(launcher.visible);
        assert_eq!(launcher.hides, 0);
    }

    #[test]
    fn blur_after_focus_hides_when_no_summon_guard_is_active() {
        let base = Instant::now();
        let mut launcher = Launcher::new(true);

        assert_eq!(launcher.activation(true, base), FocusDecision::Ignore);
        assert!(launcher.visible);
        assert_eq!(launcher.activation(false, ms(base, 1)), FocusDecision::Hide);
        assert!(!launcher.visible);
    }

    #[test]
    fn summon_guard_ignores_transitional_blur_including_a_brief_focus() {
        let base = Instant::now();
        let mut launcher = Launcher::new(true);
        launcher.activation(true, base);
        launcher.activation(false, ms(base, 1));
        assert!(!launcher.visible);

        launcher.summon(ms(base, 50));
        assert!(launcher.visible);
        assert_eq!(
            launcher.activation(true, ms(base, 60)),
            FocusDecision::Ignore
        );
        assert_eq!(
            launcher.activation(false, ms(base, 50 + 299)),
            FocusDecision::Ignore
        );
        assert!(launcher.visible);
        assert_eq!(launcher.hides, 1);
    }

    #[test]
    fn blur_after_the_summon_guard_hides() {
        let base = Instant::now();
        let mut launcher = Launcher::new(true);

        launcher.summon(base);
        launcher.activation(true, ms(base, 20));
        assert_eq!(
            launcher.activation(false, ms(base, 299)),
            FocusDecision::Ignore
        );
        assert!(launcher.visible);

        assert_eq!(
            launcher.activation(false, ms(base, 300)),
            FocusDecision::Hide
        );
        assert!(!launcher.visible);
    }

    #[test]
    fn disabled_test_mode_never_hides() {
        let base = Instant::now();
        let mut launcher = Launcher::new(false);

        launcher.activation(true, base);
        assert_eq!(
            launcher.activation(false, ms(base, 1_000)),
            FocusDecision::Ignore
        );
        launcher.summon(ms(base, 1_100));
        launcher.activation(true, ms(base, 1_120));
        assert_eq!(
            launcher.activation(false, ms(base, 2_000)),
            FocusDecision::Ignore
        );
        assert!(launcher.visible);
        assert_eq!(launcher.hides, 0);
    }

    #[test]
    fn hide_then_summon_restores_and_a_later_blur_hides_again() {
        let base = Instant::now();
        let mut launcher = Launcher::new(true);

        launcher.summon(base);
        launcher.activation(true, ms(base, 10));
        launcher.activation(false, ms(base, 400));
        assert!(!launcher.visible);

        launcher.summon(ms(base, 500));
        assert!(launcher.visible);
        assert_eq!(
            launcher.activation(false, ms(base, 700)),
            FocusDecision::Ignore
        );
        assert!(launcher.visible);

        launcher.activation(true, ms(base, 760));
        assert_eq!(
            launcher.activation(false, ms(base, 500 + 300)),
            FocusDecision::Hide
        );
        assert!(!launcher.visible);
        assert_eq!(
            launcher.activation(false, ms(base, 900)),
            FocusDecision::Ignore
        );
        assert_eq!(launcher.hides, 2);
    }

    #[test]
    fn headless_primary_window_does_not_install_a_monitor() {
        let window = draki_runtime::WindowHandleRef::headless("main");
        super::watch_window(&window);
    }

    #[test]
    fn collection_behavior_excludes_switchers_and_clears_conflicts() {
        let polluted = super::MANAGED
            | super::STATIONARY
            | super::PARTICIPATES_IN_CYCLE
            | super::MOVE_TO_ACTIVE_SPACE
            | super::FULL_SCREEN_PRIMARY
            | super::FULL_SCREEN_NONE
            | (1usize << 11);
        let behavior = super::collection_behavior_excluding_switcher(polluted);
        let required = super::CAN_JOIN_ALL_SPACES
            | super::TRANSIENT
            | super::IGNORES_CYCLE
            | super::FULL_SCREEN_AUXILIARY;
        assert_eq!(behavior & required, required);
        assert_eq!(
            behavior & (super::MANAGED | super::STATIONARY | super::PARTICIPATES_IN_CYCLE),
            0
        );
        assert_eq!(behavior & super::MOVE_TO_ACTIVE_SPACE, 0);
        assert_eq!(
            behavior & (super::FULL_SCREEN_PRIMARY | super::FULL_SCREEN_NONE),
            0
        );
        assert_ne!(behavior & (1usize << 11), 0);

        assert_eq!(
            super::collection_behavior_excluding_switcher(required),
            required
        );
    }

    #[test]
    fn exclude_from_switcher_toggle_is_safe_for_headless_windows() {
        let _guard = WindowFocusTestGuard::acquire();
        let primary = draki_runtime::WindowHandleRef::headless("main");
        let other = draki_runtime::WindowHandleRef::headless("settings");

        super::set_exclude_from_switcher(false);
        assert!(!super::exclude_from_switcher_enabled());
        super::watch_window(&primary);
        super::watch_window(&other);

        super::set_exclude_from_switcher(true);
        assert!(super::exclude_from_switcher_enabled());
        super::watch_window(&primary);
        super::watch_window(&other);
    }

    #[test]
    fn suppress_auto_hide_for_ignores_blur_until_the_deadline() {
        let _guard = WindowFocusTestGuard::acquire();
        super::set_auto_hide_enabled(true);
        super::set_auto_hide_deadline_for_test(None);
        runtime_bridge::show_launcher();
        super::prepare_latched_window_for_test();
        super::suppress_auto_hide_for(Duration::from_secs(2));
        super::on_window_activation(false);
        assert!(runtime_bridge::launcher_is_visible());

        super::set_auto_hide_deadline_for_test(Some(Instant::now() - Duration::from_millis(1)));
        super::prepare_latched_window_for_test();
        super::set_auto_hide_deadline_for_test(Some(Instant::now() - Duration::from_millis(1)));
        super::on_window_activation(false);
        assert!(!runtime_bridge::launcher_is_visible());
        super::set_auto_hide_deadline_for_test(None);
    }

    #[test]
    fn hide_launcher_clears_visible_flag_so_the_next_toggle_shows() {
        let _guard = runtime_bridge::launcher_test_guard();

        runtime_bridge::show_launcher();
        assert!(runtime_bridge::launcher_is_visible());

        runtime_bridge::hide_launcher();
        assert!(!runtime_bridge::launcher_is_visible());

        if runtime_bridge::launcher_is_visible() {
            runtime_bridge::hide_launcher();
        } else {
            runtime_bridge::show_launcher();
        }
        assert!(runtime_bridge::launcher_is_visible());
    }

    #[test]
    fn frontmost_app_identity_filters_sparks_own_pid() {
        let spark = FrontmostApp {
            pid: 42,
            bundle_id: Some("dev.draki.spark".to_string()),
            name: Some("Spark".to_string()),
        };
        assert!(external_frontmost(Some(spark), 42).is_none());

        let finder = FrontmostApp {
            pid: 99,
            bundle_id: Some("com.apple.finder".to_string()),
            name: Some("Finder".to_string()),
        };
        let kept = external_frontmost(Some(finder), 42).expect("other app");
        assert_eq!(kept.pid, 99);
        assert_eq!(kept.bundle_id.as_deref(), Some("com.apple.finder"));
        assert_eq!(kept.name.as_deref(), Some("Finder"));
        assert!(external_frontmost(None, 42).is_none());
        let _ = frontmost_app_identity();
        let _ = external_frontmost_app();
    }

    #[test]
    fn finder_frontmost_matches_bundle_id_and_falls_back_to_the_name() {
        assert!(super::is_finder_frontmost(Some("com.apple.finder"), None));
        assert!(super::is_finder_frontmost(
            Some("com.apple.finder"),
            Some("Something Else")
        ));
        assert!(super::is_finder_frontmost(None, Some("Finder")));
        assert!(super::is_finder_frontmost(Some(""), Some("Finder")));
        assert!(!super::is_finder_frontmost(
            Some("com.apple.Safari"),
            Some("Finder")
        ));
        assert!(!super::is_finder_frontmost(
            Some("com.apple.Safari"),
            Some("Safari")
        ));
        assert!(!super::is_finder_frontmost(None, Some("finder")));
        assert!(!super::is_finder_frontmost(None, None));
    }

    #[test]
    fn quick_look_key_window_ignores_blur() {
        let _guard = WindowFocusTestGuard::acquire();
        assert!(super::blur_while_quick_look(Some("QLPreviewPanel")));
        assert!(super::blur_while_quick_look(Some(
            "_QLPreviewPanelControllerWindow"
        )));
        assert!(!super::blur_while_quick_look(Some("NSWindow")));
        assert!(!super::blur_while_quick_look(None));

        runtime_bridge::show_launcher();
        assert!(runtime_bridge::launcher_is_visible());
        super::on_window_activation_with_key_class(true, None);
        super::on_window_activation_with_key_class(false, Some("QLPreviewPanel".to_string()));
        assert!(runtime_bridge::launcher_is_visible());
        assert!(super::QUICK_LOOK_OPEN.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn quick_look_close_refocuses_hides_or_ignores() {
        use super::QuickLookCloseAction;
        assert_eq!(
            super::quick_look_close_action(false, true, None, false),
            QuickLookCloseAction::Refocus
        );
        assert_eq!(
            super::quick_look_close_action(false, true, Some("QLPreviewPanel"), false),
            QuickLookCloseAction::Refocus
        );
        assert_eq!(
            super::quick_look_close_action(false, false, None, false),
            QuickLookCloseAction::Hide
        );
        assert_eq!(
            super::quick_look_close_action(false, true, Some("NSWindow"), false),
            QuickLookCloseAction::Hide
        );
        assert_eq!(
            super::quick_look_close_action(true, true, None, false),
            QuickLookCloseAction::Ignore
        );
        assert_eq!(
            super::quick_look_close_action(false, true, Some("NSWindow"), true),
            QuickLookCloseAction::Ignore
        );
    }
}
