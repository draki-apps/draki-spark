use std::ffi::{CStr, CString, c_char, c_void};

const CF_STRING_UTF8: u32 = 0x0800_0100;

struct CfRef(*mut c_void);

impl CfRef {
    fn from_owned(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for CfRef {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0.cast()) }
    }
}

pub(super) fn focused_document(pid: i32) -> Option<String> {
    if pid <= 0 || unsafe { AXIsProcessTrusted() } == 0 {
        return None;
    }
    let app = CfRef::from_owned(unsafe { AXUIElementCreateApplication(pid) })?;
    unsafe { AXUIElementSetMessagingTimeout(app.as_ptr(), 0.3) };
    let window_attr = cf_string("AXFocusedWindow")?;
    let window = copy_value(app.as_ptr(), window_attr.as_ptr())?;
    unsafe { AXUIElementSetMessagingTimeout(window.as_ptr(), 0.3) };
    let document_attr = cf_string("AXDocument")?;
    let document = copy_value(window.as_ptr(), document_attr.as_ptr())?;
    cf_to_string(document.as_ptr())
}

fn copy_value(element: *mut c_void, attribute: *const c_void) -> Option<CfRef> {
    let mut value: *const c_void = std::ptr::null();
    let status = unsafe { AXUIElementCopyAttributeValue(element, attribute, &mut value) };
    if status != 0 {
        return None;
    }
    CfRef::from_owned(value.cast_mut())
}

fn cf_string(text: &str) -> Option<CfRef> {
    let c_text = CString::new(text).ok()?;
    let created =
        unsafe { CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), CF_STRING_UTF8) };
    CfRef::from_owned(created.cast_mut())
}

fn cf_to_string(value: *const c_void) -> Option<String> {
    if value.is_null() || unsafe { CFGetTypeID(value) } != unsafe { CFStringGetTypeID() } {
        return None;
    }
    if let Some(text) = c_string_ptr(value) {
        return Some(text);
    }
    let length = unsafe { CFStringGetLength(value) };
    if length < 0 {
        return None;
    }
    let max = unsafe { CFStringGetMaximumSizeForEncoding(length, CF_STRING_UTF8) };
    if max < 0 {
        return None;
    }
    let mut buffer = vec![0u8; max as usize + 1];
    let ok = unsafe {
        CFStringGetCString(
            value,
            buffer.as_mut_ptr().cast(),
            buffer.len() as isize,
            CF_STRING_UTF8,
        )
    };
    if ok == 0 {
        return None;
    }
    c_string_from_buf(&buffer)
}

fn c_string_ptr(value: *const c_void) -> Option<String> {
    let ptr = unsafe { CFStringGetCStringPtr(value, CF_STRING_UTF8) };
    if ptr.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn c_string_from_buf(buffer: &[u8]) -> Option<String> {
    let end = buffer
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(buffer.len());
    String::from_utf8(buffer[..end].to_vec()).ok()
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        cstr: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFStringGetLength(value: *const c_void) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(
        value: *const c_void,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFStringGetCStringPtr(value: *const c_void, encoding: u32) -> *const c_char;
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
    fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32) -> i32;
}
