use std::ffi::{CStr, c_char, c_void};

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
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

pub(in crate::window_focus) fn frontmost_app_identity() -> Option<super::FrontmostApp> {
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
        let pid = send0_i32(app, selector(c"processIdentifier"));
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

unsafe fn selector(name: &CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn send0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel)
    }
}

unsafe fn send0_i32(recv: *mut c_void, sel: *const c_void) -> i32 {
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> i32;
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
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}
