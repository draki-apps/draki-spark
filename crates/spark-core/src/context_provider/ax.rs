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
    unsafe { AXUIElementSetMessagingTimeout(app.as_ptr(), 0.25) };
    let window_attr = cf_string("AXFocusedWindow")?;
    let window = copy_value(app.as_ptr(), window_attr.as_ptr())?;
    unsafe { AXUIElementSetMessagingTimeout(window.as_ptr(), 0.25) };
    let document_attr = cf_string("AXDocument")?;
    let document = copy_value(window.as_ptr(), document_attr.as_ptr())?;
    cf_to_string(document.as_ptr())
}

pub(super) fn focused_element_role(pid: i32) -> Option<String> {
    if pid <= 0 || unsafe { AXIsProcessTrusted() } == 0 {
        return None;
    }
    let app = CfRef::from_owned(unsafe { AXUIElementCreateApplication(pid) })?;
    unsafe { AXUIElementSetMessagingTimeout(app.as_ptr(), 0.06) };
    let focused_attr = cf_string("AXFocusedUIElement")?;
    let focused = copy_value(app.as_ptr(), focused_attr.as_ptr())?;
    unsafe { AXUIElementSetMessagingTimeout(focused.as_ptr(), 0.06) };
    let role_attr = cf_string("AXRole")?;
    let role = copy_value(focused.as_ptr(), role_attr.as_ptr())?;
    cf_to_string(role.as_ptr())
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
    let Ok(length_u) = usize::try_from(length) else {
        return None;
    };
    if length_u > 65_536 {
        return None;
    }
    let max = unsafe { CFStringGetMaximumSizeForEncoding(length, CF_STRING_UTF8) };
    let Ok(max_u) = usize::try_from(max) else {
        return None;
    };
    if max_u > 262_144 {
        return None;
    }
    let mut buffer = vec![0u8; max_u + 1];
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

#[cfg(test)]
mod tests {
    use super::{c_string_from_buf, focused_document, focused_element_role};

    #[test]
    fn ax_helpers_reject_nonpositive_pids_and_decode_utf8_buffers() {
        assert!(focused_document(0).is_none());
        assert!(focused_document(-5).is_none());
        assert!(focused_element_role(0).is_none());
        assert!(focused_element_role(-1).is_none());
        assert_eq!(
            c_string_from_buf(b"file:///var/tmp/\xE6\x96\x87\xE6\xA1\xA3\0trailing").as_deref(),
            Some("file:///var/tmp/文档")
        );
        assert!(c_string_from_buf(&[0xff, 0xfe, 0x00]).is_none());
    }
}
