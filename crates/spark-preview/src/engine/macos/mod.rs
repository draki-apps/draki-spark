#![allow(unused_imports)]
use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use super::{RENDER_TIMEOUT, atomic_write, cache_path, png_dimensions};

#[cfg(target_arch = "aarch64")]
type ObjcBool = bool;
#[cfg(not(target_arch = "aarch64"))]
type ObjcBool = i8;

const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;
const BLOCK_HAS_SIGNATURE: i32 = 1 << 30;
const UTF8: u32 = 0x0800_0100;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

struct RunLoopSlot(Mutex<Option<*mut c_void>>);

// The pointer is a `CFRunLoopRef` borrowed from the rendering thread. It is
// cleared under this mutex before that thread leaves `quicklook_now`, and
// `CFRunLoopWakeUp` only runs while the mutex is held.
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Send for RunLoopSlot {}
#[allow(clippy::non_send_fields_in_send_ty)]
unsafe impl Sync for RunLoopSlot {}

impl RunLoopSlot {
    fn new() -> Self {
        Self(Mutex::new(None))
    }

    fn store(&self, run_loop: *mut c_void) {
        *self.lock() = Some(run_loop);
    }

    fn clear(&self) {
        *self.lock() = None;
    }

    fn wake_if_present(&self) {
        let guard = self.lock();
        if let Some(run_loop) = *guard {
            unsafe { CFRunLoopWakeUp(run_loop) }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<*mut c_void>> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }
}

struct ClearRunLoop<'a>(&'a RunLoopSlot);

impl Drop for ClearRunLoop<'_> {
    fn drop(&mut self) {
        self.0.clear();
    }
}

struct RenderSlot {
    done: AtomicBool,
    success: AtomicBool,
    run_loop: RunLoopSlot,
    png: Mutex<Vec<u8>>,
}

#[repr(C)]
struct ThumbBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut ThumbBlock, *mut c_void, *mut c_void),
    descriptor: *const BlockDescriptor,
    slot: *const RenderSlot,
}

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C" fn(*mut c_void, *const c_void),
    dispose: unsafe extern "C" fn(*const c_void),
    signature: *const u8,
}

unsafe impl Sync for BlockDescriptor {}

static THUMB_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
    reserved: 0,
    size: std::mem::size_of::<ThumbBlock>(),
    copy: block_copy,
    dispose: block_dispose,
    signature: c"v@?@@".as_ptr().cast(),
};

#[allow(clippy::duplicated_attributes)]
#[link(name = "objc", kind = "dylib")]
#[link(name = "System", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AppKit", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "ImageIO", kind = "framework")]
#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn pthread_main_np() -> i32;
    fn dlopen(path: *const c_char, mode: i32) -> *mut c_void;

    static _NSConcreteStackBlock: c_void;
    static kCFRunLoopDefaultMode: *const c_void;
    static kCGImagePropertyPixelWidth: *const c_void;
    static kCGImagePropertyPixelHeight: *const c_void;

    fn CFRelease(value: *const c_void);
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        cstr: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFURLCreateFromFileSystemRepresentation(
        alloc: *const c_void,
        buffer: *const u8,
        len: isize,
        is_directory: u8,
    ) -> *const c_void;
    fn CFDataCreateMutable(alloc: *const c_void, capacity: isize) -> *mut c_void;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFDataGetLength(data: *const c_void) -> isize;
    fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> u8;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopWakeUp(run_loop: *mut c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after: u8) -> i32;

    fn CGImageSourceCreateWithURL(url: *const c_void, options: *const c_void) -> *mut c_void;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: *mut c_void,
        index: usize,
        options: *const c_void,
    ) -> *const c_void;
    fn CGImageDestinationCreateWithData(
        data: *mut c_void,
        type_id: *const c_void,
        count: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageDestinationAddImage(dest: *mut c_void, image: *mut c_void, properties: *const c_void);
    fn CGImageDestinationFinalize(dest: *mut c_void) -> bool;
    fn CGImageRetain(image: *mut c_void) -> *mut c_void;
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextSetRGBFillColor(ctx: *mut c_void, r: f64, g: f64, b: f64, a: f64);
    fn CGContextFillRect(ctx: *mut c_void, rect: CGRect);
    fn CGContextConcatCTM(ctx: *mut c_void, transform: CGAffineTransform);
    fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *mut c_void;

    fn CGPDFDocumentCreateWithURL(url: *const c_void) -> *mut c_void;
    fn CGPDFDocumentRelease(doc: *mut c_void);
    fn CGPDFDocumentGetNumberOfPages(doc: *mut c_void) -> usize;
    fn CGPDFDocumentGetPage(doc: *mut c_void, page: usize) -> *mut c_void;
    fn CGPDFPageGetBoxRect(page: *mut c_void, pdf_box: i32) -> CGRect;
    fn CGPDFPageGetDrawingTransform(
        page: *mut c_void,
        pdf_box: i32,
        rect: CGRect,
        rotate: i32,
        preserve_aspect: bool,
    ) -> CGAffineTransform;
    fn CGContextDrawPDFPage(ctx: *mut c_void, page: *mut c_void);
    fn CMTimeGetSeconds(time: CMTime) -> f64;
}

struct Cf(*const c_void);

impl Drop for Cf {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe { CFRelease(self.0) }
    }
}

struct Retained(*mut c_void);

impl Drop for Retained {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe {
            msg0(self.0, sel(c"release"));
        }
    }
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Option<Self> {
        unsafe {
            let pool = msg0(class(c"NSAutoreleasePool")?, sel(c"alloc"));
            let pool = msg0(pool, sel(c"init"));
            if pool.is_null() {
                None
            } else {
                Some(Self(pool))
            }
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
    }
}

mod objc;
mod pdf;
mod quicklook;

pub(super) use pdf::image_size;
pub(super) use pdf::media_info;
pub(super) use pdf::pdf_preview;
pub(super) use pdf::quicklook_png;

use objc::*;
#[allow(unused_imports)]
use pdf::*;
use quicklook::*;
