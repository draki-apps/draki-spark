use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicPtr, Ordering};

use super::super::on_window_activation;
use super::objc::*;

pub(in crate::window_focus) fn key_window_class() -> Option<String> {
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

pub(in crate::window_focus) fn quick_look_close_context() -> (bool, Option<String>, bool) {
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
        let spark = super::SPARK_WINDOW.load(Ordering::SeqCst);
        let spark_is_key = !key.is_null() && key == spark;
        (active, class_name(key), spark_is_key)
    }
}

pub(in crate::window_focus) fn refocus_spark_window() {
    unsafe {
        if pthread_main_np() == 0 {
            return;
        }
        let window = super::SPARK_WINDOW.load(Ordering::SeqCst);
        if window.is_null() {
            return;
        }
        let _: *mut c_void = send1(window, selector(c"makeKeyAndOrderFront:"), std::ptr::null());
    }
    on_window_activation(true);
}

pub(in crate::window_focus) fn close_visible_quick_look() {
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
        super::super::suppress_quick_look_refocus();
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

pub(in crate::window_focus) fn class_name(obj: *mut c_void) -> Option<String> {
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

pub(in crate::window_focus) fn frontmost_app_identity() -> Option<super::super::FrontmostApp> {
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
        let mut slot: Option<super::super::FrontmostApp> = None;
        let slot_ptr: *mut Option<super::super::FrontmostApp> = &mut slot;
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
        let slot = &mut *context.cast::<Option<super::super::FrontmostApp>>();
        *slot = read_frontmost_app();
    }
}

unsafe fn read_frontmost_app() -> Option<super::super::FrontmostApp> {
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
            Some(super::super::FrontmostApp {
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
