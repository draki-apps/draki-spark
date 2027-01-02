use std::ffi::{CStr, c_void};

use super::{
    CF_STRING_UTF8, CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFBooleanGetTypeID,
    CFBooleanGetValue, CFDictionaryGetTypeID, CFDictionaryGetValue, CFGetTypeID, CFNumberGetTypeID,
    CFNumberGetValue, CFStringGetCString, CFStringGetCStringPtr, CFStringGetLength,
    CFStringGetMaximumSizeForEncoding, CFStringGetTypeID, kCGWindowAlpha, kCGWindowIsOnscreen,
    kCGWindowLayer, kCGWindowName, kCGWindowOwnerName, kCGWindowOwnerPID,
};

const CF_NUMBER_SINT32: isize = 3;
const CF_NUMBER_SINT64: isize = 4;
const CF_NUMBER_FLOAT32: isize = 5;
const CF_NUMBER_FLOAT64: isize = 6;
const STACK_UTF8_BUF_LEN: usize = 256;

pub fn string_from_cf(value: *mut c_void) -> String {
    if value.is_null() || !is_type(value, string_type()) {
        return String::new();
    }
    unsafe {
        let direct = CFStringGetCStringPtr(value.cast(), CF_STRING_UTF8);
        if !direct.is_null() {
            return CStr::from_ptr(direct).to_string_lossy().into_owned();
        }
        let length = CFStringGetLength(value.cast());
        if length <= 0 || length > 16_384 {
            return String::new();
        }
        let max = CFStringGetMaximumSizeForEncoding(length, CF_STRING_UTF8);
        if max <= 0 || max > 65_536 {
            return String::new();
        }
        let needed = (max as usize).saturating_add(1);
        if needed <= STACK_UTF8_BUF_LEN {
            let mut stack_buf = [0u8; STACK_UTF8_BUF_LEN];
            let ok = CFStringGetCString(
                value.cast(),
                stack_buf.as_mut_ptr().cast(),
                needed as isize,
                CF_STRING_UTF8,
            );
            if ok == 0 {
                return String::new();
            }
            return CStr::from_ptr(stack_buf.as_ptr().cast())
                .to_string_lossy()
                .into_owned();
        }
        let mut buffer = vec![0u8; needed];
        let ok = CFStringGetCString(
            value.cast(),
            buffer.as_mut_ptr().cast(),
            buffer.len() as isize,
            CF_STRING_UTF8,
        );
        if ok == 0 {
            return String::new();
        }
        CStr::from_ptr(buffer.as_ptr().cast())
            .to_string_lossy()
            .into_owned()
    }
}

pub fn bool_from_cf(value: *mut c_void) -> Option<bool> {
    if value.is_null() {
        return None;
    }
    if is_type(value, bool_type()) {
        return Some(unsafe { CFBooleanGetValue(value.cast()) } != 0);
    }
    i64_from_cf(value).map(|number| number != 0)
}

pub fn i64_from_cf(value: *mut c_void) -> Option<i64> {
    if value.is_null() || !is_type(value, number_type()) {
        return None;
    }
    let mut wide = 0i64;
    if unsafe {
        CFNumberGetValue(
            value.cast(),
            CF_NUMBER_SINT64,
            (&mut wide as *mut i64).cast(),
        )
    } != 0
    {
        return Some(wide);
    }
    let mut narrow = 0i32;
    if unsafe {
        CFNumberGetValue(
            value.cast(),
            CF_NUMBER_SINT32,
            (&mut narrow as *mut i32).cast(),
        )
    } != 0
    {
        return Some(i64::from(narrow));
    }
    None
}

fn f64_from_cf(value: *const c_void) -> Option<f64> {
    if value.is_null() || !is_type(value as *mut c_void, number_type()) {
        return None;
    }
    let mut wide = 0f64;
    if unsafe { CFNumberGetValue(value, CF_NUMBER_FLOAT64, (&mut wide as *mut f64).cast()) } != 0
        && wide.is_finite()
    {
        return Some(wide);
    }
    let mut narrow = 0f32;
    if unsafe { CFNumberGetValue(value, CF_NUMBER_FLOAT32, (&mut narrow as *mut f32).cast()) } != 0
        && narrow.is_finite()
    {
        return Some(f64::from(narrow));
    }
    None
}

pub fn dict_string(dict: *const c_void, key: *const c_void) -> String {
    string_from_cf(dict_get(dict, key) as *mut c_void)
}

pub fn dict_i32(dict: *const c_void, key: *const c_void) -> Option<i32> {
    let number = i64_from_cf(dict_get(dict, key) as *mut c_void)?;
    i32::try_from(number).ok()
}

pub fn dict_bool(dict: *const c_void, key: *const c_void) -> Option<bool> {
    bool_from_cf(dict_get(dict, key) as *mut c_void)
}

pub fn dict_f64(dict: *const c_void, key: *const c_void) -> Option<f64> {
    f64_from_cf(dict_get(dict, key))
}

fn dict_get(dict: *const c_void, key: *const c_void) -> *const c_void {
    if dict.is_null() || key.is_null() {
        return std::ptr::null();
    }
    unsafe { CFDictionaryGetValue(dict, key) }
}

pub fn array_len(array: *mut c_void) -> usize {
    if array.is_null() {
        return 0;
    }
    let count = unsafe { CFArrayGetCount(array.cast()) };
    if count <= 0 { 0 } else { count as usize }
}

pub fn array_at(array: *mut c_void, index: usize) -> *mut c_void {
    if array.is_null() || index >= array_len(array) {
        return std::ptr::null_mut();
    }
    let Ok(cf_index) = isize::try_from(index) else {
        return std::ptr::null_mut();
    };
    unsafe { CFArrayGetValueAtIndex(array.cast(), cf_index) as *mut c_void }
}

pub fn is_type(value: *mut c_void, type_id: usize) -> bool {
    !value.is_null() && unsafe { CFGetTypeID(value.cast()) } == type_id
}

fn string_type() -> usize {
    unsafe { CFStringGetTypeID() }
}

pub fn array_type() -> usize {
    unsafe { CFArrayGetTypeID() }
}

pub fn dict_type() -> usize {
    unsafe { CFDictionaryGetTypeID() }
}

fn number_type() -> usize {
    unsafe { CFNumberGetTypeID() }
}

fn bool_type() -> usize {
    unsafe { CFBooleanGetTypeID() }
}

pub fn cg_owner_pid() -> *const c_void {
    unsafe { kCGWindowOwnerPID }
}

pub fn cg_owner_name() -> *const c_void {
    unsafe { kCGWindowOwnerName }
}

pub fn cg_window_name() -> *const c_void {
    unsafe { kCGWindowName }
}

pub fn cg_window_layer() -> *const c_void {
    unsafe { kCGWindowLayer }
}

pub fn cg_window_onscreen() -> *const c_void {
    unsafe { kCGWindowIsOnscreen }
}

pub fn cg_window_alpha() -> *const c_void {
    unsafe { kCGWindowAlpha }
}
