use std::ffi::c_void;

use super::cf::{self, CfType};
use super::link;
use crate::sanitize::{
    MAX_AX_APP_NAME_CHARS, MAX_AX_BUNDLE_ID_CHARS, MAX_AX_TITLE_CHARS, MAX_CG_RECORDS,
    sanitize_ax_text,
};
use crate::types::CgRecord;

pub(crate) fn copy_cg_records() -> Vec<CgRecord> {
    let Some(list) = CfType::from_owned(unsafe { link::CGWindowListCopyWindowInfo(1 << 4, 0) })
    else {
        return Vec::new();
    };
    if !cf::is_type(list.as_ptr().cast_const(), unsafe {
        link::CFArrayGetTypeID()
    }) {
        return Vec::new();
    }
    let count = cf::array_len(list.as_ptr().cast_const()).min(10_000);
    let mut windows = Vec::new();
    for index in 0..count {
        if windows.len() >= MAX_CG_RECORDS {
            break;
        }
        let dict = cf::array_at(list.as_ptr().cast_const(), index);
        if !cf::is_type(dict, unsafe { link::CFDictionaryGetTypeID() }) {
            continue;
        }
        let layer = dict_i32(dict, unsafe { link::kCGWindowLayer }).unwrap_or(i32::MAX);
        let pid = dict_i32(dict, unsafe { link::kCGWindowOwnerPID }).unwrap_or(-1);
        if layer != 0 || pid <= 0 {
            continue;
        }
        windows.push(CgRecord {
            window_id: dict_u32(dict, unsafe { link::kCGWindowNumber }),
            pid,
            owner: sanitize_ax_text(
                &dict_string(dict, unsafe { link::kCGWindowOwnerName }),
                MAX_AX_APP_NAME_CHARS,
            ),
            title: sanitize_ax_text(
                &dict_string(dict, unsafe { link::kCGWindowName }),
                MAX_AX_TITLE_CHARS,
            ),
            layer,
            onscreen: cf::bool_from_cf(cf::dict_get(dict, unsafe { link::kCGWindowIsOnscreen }))
                .unwrap_or(false),
            alpha: cf::f64_from_cf(cf::dict_get(dict, unsafe { link::kCGWindowAlpha }))
                .unwrap_or(1.0),
        });
    }
    windows
}

pub(crate) fn bundle_id(pid: i32) -> String {
    if pid <= 0 {
        return String::new();
    }
    let _pool = cf::AutoreleasePool::new();
    unsafe {
        let class = link::objc_getClass(c"NSRunningApplication".as_ptr());
        if class.is_null() {
            return String::new();
        }
        let app = cf::msg_i32(
            class,
            cf::selector(c"runningApplicationWithProcessIdentifier:"),
            pid,
        );
        sanitize_ax_text(
            &cf::ns_string(cf::msg0(app, cf::selector(c"bundleIdentifier"))),
            MAX_AX_BUNDLE_ID_CHARS,
        )
    }
}

fn dict_string(dict: *const c_void, key: *const c_void) -> String {
    cf::string_from_cf(cf::dict_get(dict, key))
}

fn dict_i32(dict: *const c_void, key: *const c_void) -> Option<i32> {
    let number = cf::i64_from_cf(cf::dict_get(dict, key))?;
    i32::try_from(number).ok()
}

fn dict_u32(dict: *const c_void, key: *const c_void) -> u32 {
    cf::i64_from_cf(cf::dict_get(dict, key))
        .and_then(|number| u32::try_from(number).ok())
        .unwrap_or(0)
}
