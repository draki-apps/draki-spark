use std::ffi::{c_char, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct CgPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct CgSize {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct CgRect {
    pub origin: CgPoint,
    pub size: CgSize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct CfRange {
    pub location: isize,
    pub length: isize,
}

const _: () = assert!(size_of::<CgRect>() == 32);
const _: () = assert!(align_of::<CgRect>() == 8);

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(super) static kCFBooleanFalse: *const c_void;
    pub(super) fn CFRelease(value: *const c_void);
    pub(super) fn CFRetain(value: *const c_void) -> *const c_void;
    pub(super) fn CFGetTypeID(value: *const c_void) -> usize;
    pub(super) fn CFStringGetTypeID() -> usize;
    pub(super) fn CFArrayGetTypeID() -> usize;
    pub(super) fn CFDictionaryGetTypeID() -> usize;
    pub(super) fn CFNumberGetTypeID() -> usize;
    pub(super) fn CFBooleanGetTypeID() -> usize;
    pub(super) fn CFStringCreateWithCString(
        allocator: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *mut c_void;
    pub(super) fn CFStringGetLength(value: *const c_void) -> isize;
    pub(super) fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    pub(super) fn CFStringGetBytes(
        the_string: *const c_void,
        range: CfRange,
        encoding: u32,
        loss_byte: u8,
        is_external_representation: u8,
        buffer: *mut u8,
        max_buf_len: isize,
        used_buf_len: *mut isize,
    ) -> isize;
    pub(super) fn CFArrayGetCount(array: *const c_void) -> isize;
    pub(super) fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    pub(super) fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    pub(super) fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> u8;
    pub(super) fn CFBooleanGetValue(value: *const c_void) -> u8;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(super) static kCGWindowOwnerPID: *const c_void;
    pub(super) static kCGWindowOwnerName: *const c_void;
    pub(super) static kCGWindowName: *const c_void;
    pub(super) static kCGWindowLayer: *const c_void;
    pub(super) static kCGWindowAlpha: *const c_void;
    pub(super) static kCGWindowIsOnscreen: *const c_void;
    pub(super) static kCGWindowNumber: *const c_void;
    pub(super) fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut c_void;
    pub(super) fn CGMainDisplayID() -> u32;
    pub(super) fn CGDisplayBounds(display: u32) -> CgRect;
    pub(super) fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub(super) fn AXIsProcessTrusted() -> u8;
    pub(super) fn AXUIElementGetTypeID() -> usize;
    pub(super) fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    pub(super) fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    pub(super) fn AXUIElementSetAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *const c_void,
    ) -> i32;
    pub(super) fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32)
    -> i32;
    pub(super) fn AXValueCreate(kind: u32, value: *const c_void) -> *mut c_void;
    pub(super) fn AXValueGetType(value: *mut c_void) -> u32;
    pub(super) fn AXValueGetValue(value: *mut c_void, kind: u32, out: *mut c_void) -> u8;
    pub(super) fn AXValueGetTypeID() -> usize;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    pub(super) static NSAppKitVersionNumber: f64;
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    pub(super) fn objc_getClass(name: *const c_char) -> *mut c_void;
    pub(super) fn sel_registerName(name: *const c_char) -> *const c_void;
    pub(super) fn objc_msgSend();
    pub(super) fn objc_autoreleasePoolPush() -> *mut c_void;
    pub(super) fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    pub(super) fn pthread_main_np() -> i32;
    #[cfg(not(test))]
    pub(super) static _dispatch_main_q: c_void;
    #[cfg(not(test))]
    pub(super) fn dispatch_async_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}
