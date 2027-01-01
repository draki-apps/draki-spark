#![allow(unused_imports)]
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

use anyhow::Context;

#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;
#[cfg(not(target_arch = "aarch64"))]
type ObjcBool = i8;

#[allow(clippy::duplicated_attributes)]
#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AppKit", kind = "framework")]
#[link(name = "Vision", kind = "framework")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    fn pthread_main_np() -> i32;
    #[cfg(not(test))]
    static _dispatch_main_q: c_void;
    #[cfg(not(test))]
    fn dispatch_sync_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> anyhow::Result<Self> {
        unsafe {
            let pool = msg0(class(c"NSAutoreleasePool")?, sel(c"alloc"));
            let pool = msg0(pool, sel(c"init"));
            if pool.is_null() {
                anyhow::bail!("failed to create an autorelease pool");
            }
            Ok(Self(pool))
        }
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe {
            msg0(self.0, sel(c"drain"));
        }
        self.0 = std::ptr::null_mut();
    }
}

struct Retained(*mut c_void);

impl Retained {
    fn new(ptr: *mut c_void) -> Self {
        Self(ptr)
    }

    fn get(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Retained {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe {
            msg0(self.0, sel(c"release"));
        }
        self.0 = std::ptr::null_mut();
    }
}

mod clipboard;
mod objc;
mod recognize;

pub(super) use clipboard::read_clipboard_png;
pub(super) use recognize::recognize;

#[allow(unused_imports)]
use clipboard::*;
use objc::*;
use recognize::*;
