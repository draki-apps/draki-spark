use std::ffi::{CStr, CString, c_void};

use super::link::{self, CfRange, CgPoint, CgRect, CgSize};

pub(super) const CF_UTF8: u32 = 0x0800_0100;
const CF_NUMBER_SINT32: isize = 3;
const CF_NUMBER_SINT64: isize = 4;
const CF_NUMBER_FLOAT64: isize = 6;
/// Maximum UTF-16 code units converted from any CFString (caps allocation at <= 8 KiB).
const MAX_CF_UTF16_UNITS: isize = 2_048;
/// Maximum UTF-8 bytes copied from any Objective-C `NSString` pointer.
const MAX_NSSTRING_BYTES: usize = 4_096;

pub(super) struct CfType(*mut c_void);

impl CfType {
    pub(super) fn from_owned(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self(ptr)) }
    }

    pub(super) fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for CfType {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe { link::CFRelease(self.0.cast_const()) };
        self.0 = std::ptr::null_mut();
    }
}

pub(super) struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    pub(super) fn new() -> Self {
        Self(unsafe { link::objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe { link::objc_autoreleasePoolPop(self.0) };
        self.0 = std::ptr::null_mut();
    }
}

pub(super) fn selector(name: &CStr) -> *const c_void {
    unsafe { link::sel_registerName(name.as_ptr()) }
}

pub(super) fn cf_string(text: &str) -> Option<CfType> {
    let Ok(c_text) = CString::new(text) else {
        return None;
    };
    CfType::from_owned(unsafe {
        link::CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), CF_UTF8)
    })
}

pub(super) fn is_type(value: *const c_void, type_id: usize) -> bool {
    !value.is_null() && unsafe { link::CFGetTypeID(value) == type_id }
}

/// Converts a bounded prefix (`<= 2048` UTF-16 code units) of `CFStringRef` into UTF-8
/// without ever reading an unbounded `CFStringGetCStringPtr` buffer or dropping giant titles.
pub(super) fn string_from_cf(value: *const c_void) -> String {
    if !is_type(value, unsafe { link::CFStringGetTypeID() }) {
        return String::new();
    }
    unsafe {
        let total_len = link::CFStringGetLength(value);
        if total_len <= 0 {
            return String::new();
        }
        let capped_len = total_len.min(MAX_CF_UTF16_UNITS);
        let max_bytes = link::CFStringGetMaximumSizeForEncoding(capped_len, CF_UTF8);
        if max_bytes <= 0 || max_bytes > 16_384 {
            return String::new();
        }
        let cap = usize::try_from(max_bytes).unwrap_or(0);
        if cap == 0 {
            return String::new();
        }
        let mut buffer = vec![0u8; cap];
        let mut used: isize = 0;
        let converted = link::CFStringGetBytes(
            value,
            CfRange {
                location: 0,
                length: capped_len,
            },
            CF_UTF8,
            b'?',
            0,
            buffer.as_mut_ptr(),
            max_bytes,
            &raw mut used,
        );
        if converted <= 0 || used <= 0 {
            return String::new();
        }
        let byte_len = usize::try_from(used).unwrap_or(0).min(buffer.len());
        String::from_utf8_lossy(&buffer[..byte_len]).into_owned()
    }
}

pub(super) fn dict_get(dict: *const c_void, key: *const c_void) -> *const c_void {
    if dict.is_null() || key.is_null() {
        return std::ptr::null();
    }
    unsafe { link::CFDictionaryGetValue(dict, key) }
}

pub(super) fn i64_from_cf(value: *const c_void) -> Option<i64> {
    if !is_type(value, unsafe { link::CFNumberGetTypeID() }) {
        return None;
    }
    let mut wide = 0i64;
    if unsafe { link::CFNumberGetValue(value, CF_NUMBER_SINT64, (&raw mut wide).cast()) } != 0 {
        return Some(wide);
    }
    let mut narrow = 0i32;
    if unsafe { link::CFNumberGetValue(value, CF_NUMBER_SINT32, (&raw mut narrow).cast()) } != 0 {
        return Some(i64::from(narrow));
    }
    None
}

pub(super) fn f64_from_cf(value: *const c_void) -> Option<f64> {
    if !is_type(value, unsafe { link::CFNumberGetTypeID() }) {
        return None;
    }
    let mut wide = 0f64;
    if unsafe { link::CFNumberGetValue(value, CF_NUMBER_FLOAT64, (&raw mut wide).cast()) } != 0 {
        Some(wide)
    } else {
        None
    }
}

pub(super) fn bool_from_cf(value: *const c_void) -> Option<bool> {
    if value.is_null() {
        return None;
    }
    if is_type(value, unsafe { link::CFBooleanGetTypeID() }) {
        return Some(unsafe { link::CFBooleanGetValue(value) } != 0);
    }
    i64_from_cf(value).map(|number| number != 0)
}

pub(super) fn array_len(array: *const c_void) -> usize {
    if !is_type(array, unsafe { link::CFArrayGetTypeID() }) {
        return 0;
    }
    let count = unsafe { link::CFArrayGetCount(array) };
    usize::try_from(count).unwrap_or(0)
}

pub(super) fn array_at(array: *const c_void, index: usize) -> *const c_void {
    if array.is_null() {
        return std::ptr::null();
    }
    unsafe { link::CFArrayGetValueAtIndex(array, isize::try_from(index).unwrap_or(isize::MAX)) }
}

pub(super) unsafe fn msg0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
    if recv.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { msg_send(recv, sel) }
}

pub(super) unsafe fn msg_i32(recv: *mut c_void, sel: *const c_void, arg: i32) -> *mut c_void {
    if recv.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        let msg: unsafe extern "C" fn(*mut c_void, *const c_void, i32) -> *mut c_void =
            std::mem::transmute(link::objc_msgSend as *const ());
        msg(recv, sel, arg)
    }
}

pub(super) unsafe fn msg_usize(recv: *mut c_void, sel: *const c_void) -> usize {
    if recv.is_null() {
        return 0;
    }
    unsafe { msg_send(recv, sel) }
}

pub(super) unsafe fn msg_index(recv: *mut c_void, sel: *const c_void, index: usize) -> *mut c_void {
    if recv.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        let msg: unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void =
            std::mem::transmute(link::objc_msgSend as *const ());
        msg(recv, sel, index)
    }
}

pub(super) unsafe fn msg_f64(recv: *mut c_void, sel: *const c_void) -> f64 {
    if recv.is_null() {
        return 1.0;
    }
    unsafe { msg_send(recv, sel) }
}

pub(super) unsafe fn msg_rect(recv: *mut c_void, sel: *const c_void) -> CgRect {
    if recv.is_null() {
        return zero_rect();
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        msg_send(recv, sel)
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        unsafe extern "C" {
            fn objc_msgSend_stret(rect: *mut CgRect, recv: *mut c_void, sel: *const c_void);
        }
        let mut rect = zero_rect();
        objc_msgSend_stret(&raw mut rect, recv, sel);
        rect
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        let _ = sel;
        zero_rect()
    }
}

pub(super) fn ns_string(value: *mut c_void) -> String {
    if value.is_null() {
        return String::new();
    }
    let ptr = unsafe { msg0(value, selector(c"UTF8String")) }.cast::<u8>();
    if ptr.is_null() {
        return String::new();
    }
    unsafe {
        let mut len = 0usize;
        while len < MAX_NSSTRING_BYTES && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        String::from_utf8_lossy(slice).into_owned()
    }
}

pub(super) fn zero_rect() -> CgRect {
    CgRect {
        origin: CgPoint { x: 0.0, y: 0.0 },
        size: CgSize {
            width: 0.0,
            height: 0.0,
        },
    }
}

unsafe fn msg_send<T>(recv: *mut c_void, sel: *const c_void) -> T {
    unsafe {
        let msg: unsafe extern "C" fn(*mut c_void, *const c_void) -> T =
            std::mem::transmute(link::objc_msgSend as *const ());
        msg(recv, sel)
    }
}
