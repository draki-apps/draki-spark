use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use raw_window_handle::RawWindowHandle;

use super::super::on_window_activation;

#[cfg(target_arch = "aarch64")]
pub(in crate::window_focus) type ObjcBool = bool;
#[cfg(not(target_arch = "aarch64"))]
pub(in crate::window_focus) type ObjcBool = i8;

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    pub(in crate::window_focus) fn objc_getClass(name: *const c_char) -> *mut c_void;
    pub(in crate::window_focus) fn sel_registerName(name: *const c_char) -> *const c_void;
    pub(in crate::window_focus) fn objc_allocateClassPair(
        superclass: *mut c_void,
        name: *const c_char,
        extra_bytes: usize,
    ) -> *mut c_void;
    pub(in crate::window_focus) fn objc_registerClassPair(cls: *mut c_void);
    pub(in crate::window_focus) fn class_addMethod(
        cls: *mut c_void,
        name: *const c_void,
        imp: *const c_void,
        types: *const c_char,
    ) -> ObjcBool;
    pub(in crate::window_focus) fn objc_msgSend();
    pub(in crate::window_focus) fn object_getClassName(obj: *mut c_void) -> *const c_char;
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
        let Some(name) = super::apps::class_name(window) else {
            return;
        };
        if !super::super::is_quick_look_panel_class(&name) {
            return;
        }
    }
    super::super::handle_quick_look_panel_closed();
}

pub(in crate::window_focus) unsafe fn send0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel)
    }
}

pub(in crate::window_focus) unsafe fn send1(
    recv: *mut c_void,
    sel: *const c_void,
    arg: *const c_void,
) -> *mut c_void {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel, arg)
    }
}

pub(in crate::window_focus) unsafe fn send4(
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

pub(in crate::window_focus) unsafe fn selector(name: &std::ffi::CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub(in crate::window_focus) unsafe fn ns_string(text: &std::ffi::CStr) -> *mut c_void {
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

pub(in crate::window_focus) unsafe fn observer_class() -> *mut c_void {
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

pub(in crate::window_focus) fn install(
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

pub(in crate::window_focus) fn objc_yes() -> ObjcBool {
    #[cfg(target_arch = "aarch64")]
    {
        true
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        1i8
    }
}

pub(in crate::window_focus) unsafe fn send_activation_policy(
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

pub(in crate::window_focus) unsafe fn collection_behavior(
    recv: *mut c_void,
    sel: *const c_void,
) -> usize {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel)
    }
}

pub(in crate::window_focus) unsafe fn set_collection_behavior(
    recv: *mut c_void,
    sel: *const c_void,
    behavior: usize,
) {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, usize);
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel, behavior);
    }
}

pub(in crate::window_focus) unsafe fn set_excluded_from_windows_menu(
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

/// Called only from [`super::super::watch_window`], after GPUI's
/// `did_finish_launching` has already forced `ActivationPolicy::Regular`.
pub(in crate::window_focus) unsafe fn exclude_from_switchers(ns_window: *mut c_void) {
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
        let behavior = super::super::collection_behavior_excluding_switcher(current);
        set_collection_behavior(ns_window, selector(c"setCollectionBehavior:"), behavior);
        set_excluded_from_windows_menu(
            ns_window,
            selector(c"setExcludedFromWindowsMenu:"),
            objc_yes(),
        );
    }
}

pub(in crate::window_focus) unsafe fn install_view(
    ns_view: *mut c_void,
    exclude_from_switcher: bool,
) -> *mut c_void {
    unsafe {
        if ns_view.is_null() {
            return std::ptr::null_mut();
        }
        let ns_window = send0(ns_view, selector(c"window"));
        if ns_window.is_null() {
            return std::ptr::null_mut();
        }
        super::SPARK_WINDOW.store(ns_window, Ordering::SeqCst);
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
