use std::ffi::c_void;
use std::sync::atomic::AtomicPtr;

mod apps;
mod objc;

static SPARK_WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

pub(super) use apps::{
    close_visible_quick_look, frontmost_app_identity, key_window_class, quick_look_close_context,
    refocus_spark_window,
};
pub(super) use objc::install;
