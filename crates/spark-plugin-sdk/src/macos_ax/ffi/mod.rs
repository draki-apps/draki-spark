use std::ffi::{CStr, c_char, c_void};

use super::{AxCallError, PlatformAccess};

mod cf;

pub(super) use cf::{
    array_at, array_len, array_type, cg_owner_name, cg_owner_pid, cg_window_alpha, cg_window_layer,
    cg_window_name, cg_window_onscreen, dict_bool, dict_f64, dict_i32, dict_string, dict_type,
    is_type,
};
use cf::{bool_from_cf, i64_from_cf, string_from_cf};

const CF_STRING_UTF8: u32 = 0x0800_0100;
pub(super) const AX_API_DISABLED: i32 = -25211;
pub(super) const AX_ACTION_UNSUPPORTED: i32 = -25206;
const AX_INVALID_ELEMENT: i32 = -25202;
const AX_CANNOT_COMPLETE: i32 = -25204;

pub(super) struct CfRef(*mut c_void);

impl CfRef {
    pub(super) fn from_owned(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for CfRef {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0.cast()) }
    }
}

pub(super) struct AxNames {
    pub(super) role: CfRef,
    pub(super) subrole: CfRef,
    pub(super) title: CfRef,
    pub(super) enabled: CfRef,
    pub(super) children: CfRef,
    pub(super) menu_bar: CfRef,
    pub(super) windows: CfRef,
    pub(super) minimized: CfRef,
    pub(super) main_attr: CfRef,
    pub(super) focused: CfRef,
    pub(super) cmd_char: CfRef,
    pub(super) cmd_mods: CfRef,
    pub(super) cmd_glyph: CfRef,
    pub(super) cmd_virtual: CfRef,
    pub(super) press: CfRef,
    pub(super) raise: CfRef,
}

impl AxNames {
    pub(super) fn new() -> Option<Self> {
        Some(Self {
            role: cfstr(c"AXRole")?,
            subrole: cfstr(c"AXSubrole")?,
            title: cfstr(c"AXTitle")?,
            enabled: cfstr(c"AXEnabled")?,
            children: cfstr(c"AXChildren")?,
            menu_bar: cfstr(c"AXMenuBar")?,
            windows: cfstr(c"AXWindows")?,
            minimized: cfstr(c"AXMinimized")?,
            main_attr: cfstr(c"AXMain")?,
            focused: cfstr(c"AXFocused")?,
            cmd_char: cfstr(c"AXMenuItemCmdChar")?,
            cmd_mods: cfstr(c"AXMenuItemCmdModifiers")?,
            cmd_glyph: cfstr(c"AXMenuItemCmdGlyph")?,
            cmd_virtual: cfstr(c"AXMenuItemCmdVirtualKey")?,
            press: cfstr(c"AXPress")?,
            raise: cfstr(c"AXRaise")?,
        })
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFRetain(cf: *const c_void) -> *const c_void;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFDictionaryGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        cstr: *const c_char,
        encoding: u32,
    ) -> *mut c_void;
    fn CFStringGetLength(value: *const c_void) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(
        value: *const c_void,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFStringGetCStringPtr(value: *const c_void, encoding: u32) -> *const c_char;
    fn CFArrayGetCount(array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> u8;
    fn CFBooleanGetValue(value: *const c_void) -> u8;
    static kCFBooleanTrue: *const c_void;
    static kCFBooleanFalse: *const c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGWindowOwnerPID: *const c_void;
    static kCGWindowOwnerName: *const c_void;
    static kCGWindowName: *const c_void;
    static kCGWindowLayer: *const c_void;
    static kCGWindowAlpha: *const c_void;
    static kCGWindowIsOnscreen: *const c_void;
    fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: *mut c_void,
        attribute: *const c_void,
        value: *const c_void,
    ) -> i32;
    fn AXUIElementPerformAction(element: *mut c_void, action: *const c_void) -> i32;
    fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32) -> i32;
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

pub(super) fn platform_access() -> PlatformAccess {
    let trusted = unsafe { AXIsProcessTrusted() } != 0;
    if trusted {
        PlatformAccess::Ready
    } else {
        PlatformAccess::Untrusted
    }
}

pub(super) fn ensure_access() -> Result<(), AxCallError> {
    if unsafe { AXIsProcessTrusted() } == 0 {
        Err(AxCallError::Untrusted)
    } else {
        Ok(())
    }
}

pub(super) fn map_ax_error(code: i32, fallback: &str) -> AxCallError {
    match code {
        0 => AxCallError::Failed(fallback.to_owned()),
        AX_API_DISABLED => AxCallError::Untrusted,
        AX_INVALID_ELEMENT => AxCallError::Failed("that item is no longer available".to_owned()),
        AX_CANNOT_COMPLETE => {
            AxCallError::Failed("the app did not respond to Accessibility".to_owned())
        }
        other => AxCallError::Failed(format!("{fallback} ({other})")),
    }
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn push() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

pub(super) fn activate_pid(pid: i32) -> bool {
    if pid <= 0 {
        return false;
    }
    let _pool = AutoreleasePool::push();
    unsafe {
        let class = objc_getClass(c"NSRunningApplication".as_ptr());
        if class.is_null() {
            return false;
        }
        let app = msg_i32(class, sel(c"runningApplicationWithProcessIdentifier:"), pid);
        if app.is_null() {
            return false;
        }
        msg_void(app, sel(c"unhide"));
        // NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps
        msg_usize(app, sel(c"activateWithOptions:"), 1 | 2);
        true
    }
}

fn sel(name: &CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn msg_i32(recv: *mut c_void, selector: *const c_void, arg: i32) -> *mut c_void {
    unsafe {
        let send = std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(*mut c_void, *const c_void, i32) -> *mut c_void,
        >(objc_msgSend as *const ());
        send(recv, selector, arg)
    }
}

unsafe fn msg_void(recv: *mut c_void, selector: *const c_void) {
    unsafe {
        let send = std::mem::transmute::<*const (), unsafe extern "C" fn(*mut c_void, *const c_void)>(
            objc_msgSend as *const (),
        );
        send(recv, selector);
    }
}

unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void, arg: usize) {
    unsafe {
        let send = std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(*mut c_void, *const c_void, usize),
        >(objc_msgSend as *const ());
        send(recv, selector, arg);
    }
}

pub(super) fn create_app(pid: i32) -> Option<CfRef> {
    if pid <= 0 {
        return None;
    }
    CfRef::from_owned(unsafe { AXUIElementCreateApplication(pid) })
}

pub(super) fn set_timeout(element: *mut c_void, seconds: f32) {
    if element.is_null() {
        return;
    }
    let _ = unsafe { AXUIElementSetMessagingTimeout(element, seconds) };
}

fn cfstr(text: &CStr) -> Option<CfRef> {
    CfRef::from_owned(unsafe {
        CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), CF_STRING_UTF8)
    })
}

pub(super) fn retain(ptr: *mut c_void) -> Option<CfRef> {
    if ptr.is_null() {
        return None;
    }
    CfRef::from_owned(unsafe { CFRetain(ptr.cast()) } as *mut c_void)
}

fn copy_value(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
    if element.is_null() {
        return None;
    }
    let mut value: *const c_void = std::ptr::null();
    let err =
        unsafe { AXUIElementCopyAttributeValue(element, attribute.as_ptr().cast(), &mut value) };
    if err != 0 {
        return None;
    }
    CfRef::from_owned(value as *mut c_void)
}

pub(super) fn copy_string(element: *mut c_void, attribute: &CfRef) -> String {
    copy_value(element, attribute)
        .as_ref()
        .map(|value| string_from_cf(value.as_ptr()))
        .unwrap_or_default()
}

pub(super) fn copy_bool(element: *mut c_void, attribute: &CfRef) -> Option<bool> {
    let value = copy_value(element, attribute)?;
    bool_from_cf(value.as_ptr())
}

pub(super) fn copy_i64(element: *mut c_void, attribute: &CfRef) -> Option<i64> {
    let value = copy_value(element, attribute)?;
    i64_from_cf(value.as_ptr())
}

pub(super) fn copy_array(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
    let value = copy_value(element, attribute)?;
    if is_type(value.as_ptr(), array_type()) {
        Some(value)
    } else {
        None
    }
}

pub(super) fn copy_element(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
    copy_value(element, attribute).filter(|value| !value.as_ptr().is_null())
}

pub(super) fn set_bool(element: *mut c_void, attribute: &CfRef, value: bool) -> i32 {
    if element.is_null() {
        return AX_INVALID_ELEMENT;
    }
    let flag = if value {
        unsafe { kCFBooleanTrue }
    } else {
        unsafe { kCFBooleanFalse }
    };
    unsafe { AXUIElementSetAttributeValue(element, attribute.as_ptr().cast(), flag) }
}

pub(super) fn perform(element: *mut c_void, action: &CfRef) -> i32 {
    if element.is_null() {
        return AX_INVALID_ELEMENT;
    }
    unsafe { AXUIElementPerformAction(element, action.as_ptr().cast()) }
}

pub(super) fn copy_raw_window_list() -> *mut c_void {
    unsafe { CGWindowListCopyWindowInfo(1 << 4, 0) }
}
