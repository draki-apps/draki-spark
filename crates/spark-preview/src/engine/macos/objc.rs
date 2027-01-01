#![allow(unused_imports)]
#[allow(unused_imports)]
use super::*;

pub(super) fn file_url(path: &Path) -> Option<*mut c_void> {
    let text = path.to_string_lossy();
    let c_path = std::ffi::CString::new(text.as_ref()).ok()?;
    unsafe {
        let ns_path = ns_string(c_path.as_c_str())?;
        let url = msg1(class(c"NSURL")?, sel(c"fileURLWithPath:"), ns_path);
        if url.is_null() { None } else { Some(url) }
    }
}

pub(super) fn load_frameworks() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        for name in [
            c"/System/Library/Frameworks/QuickLookThumbnailing.framework/QuickLookThumbnailing",
            c"/System/Library/Frameworks/PDFKit.framework/PDFKit",
            c"/System/Library/Frameworks/AVFoundation.framework/AVFoundation",
            c"/System/Library/Frameworks/ImageIO.framework/ImageIO",
            c"/System/Library/Frameworks/AppKit.framework/AppKit",
        ] {
            let _ = dlopen(name.as_ptr(), 10);
        }
    });
}

pub(super) fn run_off_main<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    if std::thread::Builder::new()
        .name("spark-preview".to_string())
        .spawn(move || {
            let _ = tx.send(work());
        })
        .is_err()
    {
        return None;
    }
    let started = Instant::now();
    let budget = Duration::from_secs(8);
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(value) => return Some(value),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if started.elapsed() > budget {
                    return None;
                }
                if unsafe { pthread_main_np() } != 0 {
                    unsafe {
                        let mode = kCFRunLoopDefaultMode;
                        if !mode.is_null() {
                            let _ = CFRunLoopRunInMode(mode, 0.02, 1);
                        }
                    }
                }
            }
        }
    }
}

pub(super) unsafe fn dict_u32(dict: *const c_void, key: *const c_void) -> Option<u32> {
    unsafe {
        let value = CFDictionaryGetValue(dict, key);
        if value.is_null() {
            return None;
        }
        let mut number = 0i64;
        if CFNumberGetValue(value, 4, (&raw mut number).cast()) == 0 {
            return None;
        }
        u32::try_from(number).ok()
    }
}

pub(super) unsafe fn cf_string(text: &str) -> Option<*const c_void> {
    let c_text = std::ffi::CString::new(text).ok()?;
    unsafe {
        let value = CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), UTF8);
        if value.is_null() { None } else { Some(value) }
    }
}

pub(super) unsafe fn class(name: &CStr) -> Option<*mut c_void> {
    unsafe {
        let value = objc_getClass(name.as_ptr());
        if value.is_null() { None } else { Some(value) }
    }
}

pub(super) fn sel(name: &CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub(super) unsafe fn ns_string(text: &CStr) -> Option<*mut c_void> {
    unsafe {
        let value = msg1(
            class(c"NSString")?,
            sel(c"stringWithUTF8String:"),
            text.as_ptr().cast(),
        );
        if value.is_null() { None } else { Some(value) }
    }
}

pub(super) fn objc_no() -> ObjcBool {
    #[cfg(target_arch = "aarch64")]
    {
        false
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        0
    }
}

pub(super) fn objc_truthy(value: ObjcBool) -> bool {
    #[cfg(target_arch = "aarch64")]
    {
        value
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        value != 0
    }
}

pub(super) unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg1(
    recv: *mut c_void,
    selector: *const c_void,
    arg: *const c_void,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg)
    }
}

pub(super) unsafe fn msg2(
    recv: *mut c_void,
    selector: *const c_void,
    first: *mut c_void,
    second: *mut c_void,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *mut c_void,
            *mut c_void,
        ) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, first, second)
    }
}

pub(super) unsafe fn msg_void2(
    recv: *mut c_void,
    selector: *const c_void,
    first: *mut c_void,
    second: *mut c_void,
) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, first, second);
    }
}

pub(super) unsafe fn msg_bool(
    recv: *mut c_void,
    selector: *const c_void,
    arg: *const c_void,
) -> bool {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> ObjcBool;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        objc_truthy(func(recv, selector, arg))
    }
}

pub(super) unsafe fn msg_set_bool(recv: *mut c_void, selector: *const c_void, arg: ObjcBool) {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, ObjcBool);
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg);
    }
}

pub(super) unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void) -> usize {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg_usize_obj(
    recv: *mut c_void,
    selector: *const c_void,
    arg: usize,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg)
    }
}

pub(super) unsafe fn msg_usize_id(
    recv: *mut c_void,
    selector: *const c_void,
    arg: usize,
    other: *mut c_void,
) -> *mut c_void {
    unsafe {
        type Func =
            unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg, other)
    }
}

pub(super) unsafe fn msg_ql_init(
    recv: *mut c_void,
    selector: *const c_void,
    url: *mut c_void,
    size: CGSize,
    scale: f64,
    kinds: usize,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *mut c_void,
            CGSize,
            f64,
            usize,
        ) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, url, size, scale, kinds)
    }
}

pub(super) unsafe fn msg_size_isize(
    recv: *mut c_void,
    selector: *const c_void,
    size: CGSize,
    box_kind: isize,
) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, CGSize, isize) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, size, box_kind)
    }
}

pub(super) unsafe fn msg_size(recv: *mut c_void, selector: *const c_void) -> CGSize {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CGSize;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg_cmtime(recv: *mut c_void, selector: *const c_void) -> CMTime {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CMTime;
        #[cfg(target_arch = "aarch64")]
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        #[cfg(target_arch = "x86_64")]
        let func: Func = std::mem::transmute(objc_msgSend_stret as *const ());
        func(recv, selector)
    }
}

pub(super) unsafe fn msg_transform(
    recv: *mut c_void,
    selector: *const c_void,
) -> CGAffineTransform {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> CGAffineTransform;
        #[cfg(target_arch = "aarch64")]
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        #[cfg(target_arch = "x86_64")]
        let func: Func = std::mem::transmute(objc_msgSend_stret as *const ());
        func(recv, selector)
    }
}
