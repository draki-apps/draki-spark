//! Clipboard image capture and offline OCR.
//!
//! macOS uses AppKit for pasteboard images and the Vision framework for on-device text
//! recognition. Other platforms return an empty result without touching the system.

use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

/// Reads a PNG image from the macOS general pasteboard.
///
/// Returns `None` when the pasteboard has no image, the image cannot be converted, or the
/// host is not macOS. Text-only clipboards return immediately.
pub fn read_macos_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::read_clipboard_png()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Recognizes text in an image file with the on-device Vision framework.
///
/// On non-macOS hosts this returns an empty string. A missing file is an error on macOS.
pub fn recognize_text_from_image(path: &Path) -> anyhow::Result<String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        return Ok(String::new());
    }
    #[cfg(target_os = "macos")]
    {
        if !path.is_file() {
            anyhow::bail!("image file does not exist: {}", path.display());
        }
        macos::recognize(path)
    }
}

/// Runs [`recognize_text_from_image`] on Tokio's blocking pool.
///
/// Cancellation is checked before recognition starts. Dropping the future does not abort an
/// in-flight Vision request, but a cancelled token yields an empty string instead of waiting.
/// Must be polled inside a Tokio runtime.
pub async fn recognize_text_async(
    path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<String> {
    if cancel.is_cancelled() {
        return Ok(String::new());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        return Ok(String::new());
    }
    #[cfg(target_os = "macos")]
    {
        let cancel_for_task = cancel.clone();
        let task = tokio::task::spawn_blocking(move || {
            if cancel_for_task.is_cancelled() {
                return Ok(String::new());
            }
            recognize_text_from_image(&path)
        });
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Ok(String::new()),
            joined = task => match joined {
                Ok(result) => result,
                Err(err) => Err(anyhow::anyhow!("ocr task failed: {err}")),
            },
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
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

    pub(super) fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
        unsafe {
            if pthread_main_np() != 0 {
                return read_clipboard_png_now();
            }
        }
        #[cfg(test)]
        {
            read_clipboard_png_now()
        }
        #[cfg(not(test))]
        {
            dispatch_read()
        }
    }

    #[cfg(not(test))]
    fn dispatch_read() -> Option<(Vec<u8>, u32, u32)> {
        struct Job {
            slot: *mut Option<(Vec<u8>, u32, u32)>,
        }

        unsafe extern "C" fn trampoline(context: *mut c_void) {
            if context.is_null() {
                return;
            }
            unsafe {
                let job = &*context.cast::<Job>();
                if !job.slot.is_null() {
                    *job.slot = read_clipboard_png_now();
                }
            }
        }

        let mut slot = None;
        let mut job = Job {
            slot: std::ptr::null_mut(),
        };
        job.slot = &mut slot;
        unsafe {
            let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_sync_f(queue, (&mut job as *mut Job).cast(), trampoline);
        }
        slot
    }

    fn read_clipboard_png_now() -> Option<(Vec<u8>, u32, u32)> {
        let _pool = AutoreleasePool::new().ok()?;
        unsafe { read_pasteboard_png() }
    }

    unsafe fn read_pasteboard_png() -> Option<(Vec<u8>, u32, u32)> {
        unsafe {
            let pasteboard = msg0(class(c"NSPasteboard").ok()?, sel(c"generalPasteboard"));
            if pasteboard.is_null() {
                return None;
            }
            let types = msg0(pasteboard, sel(c"types"));
            let png_type = ns_string(c"public.png")?;
            let tiff_type = ns_string(c"public.tiff")?;
            let mut data = std::ptr::null_mut();
            if !types.is_null() && msg_bool(types, sel(c"containsObject:"), png_type) {
                data = msg1(pasteboard, sel(c"dataForType:"), png_type);
            }
            if data.is_null()
                && !types.is_null()
                && msg_bool(types, sel(c"containsObject:"), tiff_type)
            {
                data = msg1(pasteboard, sel(c"dataForType:"), tiff_type);
            }
            let _image = if data.is_null() {
                let image_class = class(c"NSImage").ok()?;
                if !msg_bool(image_class, sel(c"canInitWithPasteboard:"), pasteboard) {
                    return None;
                }
                let image = msg1(
                    msg0(image_class, sel(c"alloc")),
                    sel(c"initWithPasteboard:"),
                    pasteboard,
                );
                if image.is_null() {
                    return None;
                }
                let retained = Retained::new(image);
                data = msg0(retained.get(), sel(c"TIFFRepresentation"));
                if data.is_null() {
                    return None;
                }
                Some(retained)
            } else {
                None
            };
            let rep = msg1(
                class(c"NSBitmapImageRep").ok()?,
                sel(c"imageRepWithData:"),
                data,
            );
            if rep.is_null() {
                return None;
            }
            let properties = msg0(class(c"NSDictionary").ok()?, sel(c"dictionary"));
            let encoded = msg_usize_obj(
                rep,
                sel(c"representationUsingType:properties:"),
                4,
                properties,
            );
            let bytes = data_to_vec(if encoded.is_null() { data } else { encoded })?;
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return None;
            }
            let width = dimension(msg_isize_ret(rep, sel(c"pixelsWide")));
            let height = dimension(msg_isize_ret(rep, sel(c"pixelsHigh")));
            Some((bytes, width, height))
        }
    }

    pub(super) fn recognize(path: &Path) -> anyhow::Result<String> {
        let _pool = AutoreleasePool::new()?;
        unsafe { recognize_in_pool(path) }
    }

    unsafe fn recognize_in_pool(path: &Path) -> anyhow::Result<String> {
        unsafe {
            let path_text = path.to_string_lossy();
            let path_c =
                CString::new(path_text.as_ref()).context("image path contains a nul byte")?;
            let ns_path =
                ns_string(path_c.as_c_str()).context("failed to build an image path string")?;
            let url = msg1(class(c"NSURL")?, sel(c"fileURLWithPath:"), ns_path);
            if url.is_null() {
                anyhow::bail!("failed to build a file URL for {}", path.display());
            }
            let request = Retained::new(msg0(
                msg0(class(c"VNRecognizeTextRequest")?, sel(c"alloc")),
                sel(c"init"),
            ));
            if request.get().is_null() {
                anyhow::bail!("failed to create VNRecognizeTextRequest");
            }
            msg_usize(request.get(), sel(c"setRevision:"), 3);
            msg_isize(request.get(), sel(c"setRecognitionLevel:"), 0);
            msg_bool_arg(
                request.get(),
                sel(c"setUsesLanguageCorrection:"),
                objc_yes(),
            );
            let languages = recognition_languages();
            if languages.is_null() {
                anyhow::bail!("failed to build Vision recognition languages");
            }
            msg1_void(request.get(), sel(c"setRecognitionLanguages:"), languages);
            let auto = sel(c"setAutomaticallyDetectsLanguage:");
            if msg_bool(request.get(), sel(c"respondsToSelector:"), auto) {
                msg_bool_arg(request.get(), auto, objc_yes());
            }
            let options = msg0(class(c"NSDictionary")?, sel(c"dictionary"));
            let handler = Retained::new(msg2(
                msg0(class(c"VNImageRequestHandler")?, sel(c"alloc")),
                sel(c"initWithURL:options:"),
                url,
                options,
            ));
            if handler.get().is_null() {
                anyhow::bail!("failed to create VNImageRequestHandler");
            }
            let requests =
                ns_array(&[request.get()]).context("failed to build the Vision request array")?;
            let mut error = std::ptr::null_mut();
            let ok = msg_perform(
                handler.get(),
                sel(c"performRequests:error:"),
                requests,
                &mut error,
            );
            if !ok {
                anyhow::bail!("vision text recognition failed: {}", error_message(error));
            }
            Ok(observation_text(msg0(request.get(), sel(c"results"))))
        }
    }

    unsafe fn recognition_languages() -> *mut c_void {
        unsafe {
            let hans = ns_string(c"zh-Hans");
            let hant = ns_string(c"zh-Hant");
            let english = ns_string(c"en-US");
            if hans.is_none() || hant.is_none() || english.is_none() {
                return std::ptr::null_mut();
            }
            ns_array(&[hans.unwrap(), hant.unwrap(), english.unwrap()])
                .unwrap_or(std::ptr::null_mut())
        }
    }

    unsafe fn observation_text(results: *mut c_void) -> String {
        unsafe {
            if results.is_null() {
                return String::new();
            }
            let count = msg_usize_ret(results, sel(c"count"));
            let mut lines = Vec::new();
            for index in 0..count {
                let observation = msg_index(results, sel(c"objectAtIndex:"), index);
                if observation.is_null() {
                    continue;
                }
                let candidates = msg_index(observation, sel(c"topCandidates:"), 1);
                if candidates.is_null() || msg_usize_ret(candidates, sel(c"count")) == 0 {
                    continue;
                }
                let best = msg_index(candidates, sel(c"objectAtIndex:"), 0);
                let text = ns_to_string(msg0(best, sel(c"string")));
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    lines.push(trimmed.to_string());
                }
            }
            lines.join("\n")
        }
    }

    unsafe fn error_message(error: *mut c_void) -> String {
        unsafe {
            if error.is_null() {
                return "unknown Vision error".to_string();
            }
            let text = ns_to_string(msg0(error, sel(c"localizedDescription")));
            if text.is_empty() {
                "unknown Vision error".to_string()
            } else {
                text
            }
        }
    }

    unsafe fn ns_array(items: &[*mut c_void]) -> anyhow::Result<*mut c_void> {
        unsafe {
            let array = msg_objects(
                class(c"NSArray")?,
                sel(c"arrayWithObjects:count:"),
                items.as_ptr(),
                items.len(),
            );
            if array.is_null() {
                anyhow::bail!("failed to create NSArray");
            }
            Ok(array)
        }
    }

    fn dimension(value: isize) -> u32 {
        u32::try_from(value).unwrap_or(0)
    }

    unsafe fn data_to_vec(data: *mut c_void) -> Option<Vec<u8>> {
        unsafe {
            if data.is_null() {
                return None;
            }
            let len = msg_usize_ret(data, sel(c"length"));
            if len == 0 {
                return None;
            }
            let bytes = msg0(data, sel(c"bytes")) as *const u8;
            if bytes.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(bytes, len).to_vec())
        }
    }

    unsafe fn ns_to_string(value: *mut c_void) -> String {
        unsafe {
            if value.is_null() {
                return String::new();
            }
            let ptr = msg0(value, sel(c"UTF8String")) as *const c_char;
            if ptr.is_null() {
                return String::new();
            }
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }

    unsafe fn ns_string(text: &CStr) -> Option<*mut c_void> {
        unsafe {
            let value = msg1(
                class(c"NSString").ok()?,
                sel(c"stringWithUTF8String:"),
                text.as_ptr().cast(),
            );
            if value.is_null() { None } else { Some(value) }
        }
    }

    unsafe fn class(name: &CStr) -> anyhow::Result<*mut c_void> {
        unsafe {
            let value = objc_getClass(name.as_ptr());
            if value.is_null() {
                anyhow::bail!("missing Objective-C class {}", name.to_string_lossy());
            }
            Ok(value)
        }
    }

    fn sel(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    fn objc_yes() -> ObjcBool {
        #[cfg(target_arch = "aarch64")]
        {
            true
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            1
        }
    }

    fn objc_truthy(value: ObjcBool) -> bool {
        #[cfg(target_arch = "aarch64")]
        {
            value
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            value != 0
        }
    }

    unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg1(recv: *mut c_void, selector: *const c_void, arg: *const c_void) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg)
        }
    }

    unsafe fn msg1_void(recv: *mut c_void, selector: *const c_void, arg: *const c_void) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg);
        }
    }

    unsafe fn msg2(
        recv: *mut c_void,
        selector: *const c_void,
        first: *const c_void,
        second: *const c_void,
    ) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *const c_void,
                *const c_void,
            ) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, first, second)
        }
    }

    unsafe fn msg_bool(recv: *mut c_void, selector: *const c_void, arg: *const c_void) -> bool {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void) -> ObjcBool;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            objc_truthy(func(recv, selector, arg))
        }
    }

    unsafe fn msg_bool_arg(recv: *mut c_void, selector: *const c_void, arg: ObjcBool) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, ObjcBool);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg);
        }
    }

    unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void, arg: usize) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg);
        }
    }

    unsafe fn msg_usize_ret(recv: *mut c_void, selector: *const c_void) -> usize {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg_isize(recv: *mut c_void, selector: *const c_void, arg: isize) {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, isize);
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg);
        }
    }

    unsafe fn msg_isize_ret(recv: *mut c_void, selector: *const c_void) -> isize {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg_index(recv: *mut c_void, selector: *const c_void, index: usize) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, index)
        }
    }

    unsafe fn msg_usize_obj(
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

    unsafe fn msg_objects(
        recv: *mut c_void,
        selector: *const c_void,
        objects: *const *mut c_void,
        count: usize,
    ) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *const *mut c_void,
                usize,
            ) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, objects, count)
        }
    }

    unsafe fn msg_perform(
        recv: *mut c_void,
        selector: *const c_void,
        requests: *mut c_void,
        error: *mut *mut c_void,
    ) -> bool {
        unsafe {
            type Func = unsafe extern "C" fn(
                *mut c_void,
                *const c_void,
                *mut c_void,
                *mut *mut c_void,
            ) -> ObjcBool;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            objc_truthy(func(recv, selector, requests, error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_macos_clipboard_png_does_not_panic() {
        match read_macos_clipboard_png() {
            None => {}
            Some((bytes, width, height)) => {
                assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                assert!(width > 0 && height > 0);
            }
        }
    }

    #[tokio::test]
    async fn cancelled_ocr_returns_empty_string() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let text = recognize_text_async(PathBuf::from("unused.png"), cancel)
            .await
            .expect("cancelled ocr");
        assert!(text.is_empty());
    }

    #[test]
    fn recognize_text_from_rendered_png_offline() {
        #[cfg(not(target_os = "macos"))]
        {
            let text = recognize_text_from_image(Path::new("missing.png")).expect("non-macos ocr");
            assert!(text.is_empty());
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let dir = tempfile::tempdir().expect("tempdir");
            let path = dir.path().join("ocr-sample.png");
            let rendered = render::render_ocr_sample(&path);
            if !rendered || !render::graphics_session_available() {
                assert!(
                    !render::graphics_session_available(),
                    "failed to render an OCR sample on an active graphics session"
                );
                return;
            }
            let text = recognize_text_from_image(&path).expect("vision ocr");
            let upper = text.to_ascii_uppercase();
            assert!(
                upper.contains("404") || upper.contains("ERROR") || upper.contains("ABC123"),
                "ocr text was {text:?}"
            );
            let async_text = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("runtime")
                .block_on(recognize_text_async(path, CancellationToken::new()))
                .expect("async ocr");
            assert_eq!(async_text, text);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod render {
    use std::ffi::c_void;
    use std::path::Path;

    const WIDTH: usize = 1800;
    const HEIGHT: usize = 520;

    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[repr(C)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }

    #[repr(C)]
    struct CFDictionaryKeyCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
        hash: *const c_void,
    }

    #[repr(C)]
    struct CFDictionaryValueCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
    }

    #[allow(clippy::duplicated_attributes)]
    #[link(name = "CoreFoundation", kind = "framework")]
    #[link(name = "CoreGraphics", kind = "framework")]
    #[link(name = "CoreText", kind = "framework")]
    #[link(name = "ImageIO", kind = "framework")]
    unsafe extern "C" {
        static kCTFontAttributeName: *const c_void;
        static kCTForegroundColorAttributeName: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
        static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;

        fn CFStringCreateWithCString(
            alloc: *const c_void,
            cstr: *const i8,
            encoding: u32,
        ) -> *const c_void;
        fn CFAttributedStringCreate(
            alloc: *const c_void,
            string: *const c_void,
            attributes: *const c_void,
        ) -> *const c_void;
        fn CFDictionaryCreate(
            alloc: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_call_backs: *const CFDictionaryKeyCallBacks,
            value_call_backs: *const CFDictionaryValueCallBacks,
        ) -> *const c_void;
        fn CFURLCreateFromFileSystemRepresentation(
            alloc: *const c_void,
            buffer: *const u8,
            buf_len: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFRelease(value: *const c_void);

        fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
        fn CGColorCreate(space: *mut c_void, components: *const f64) -> *mut c_void;
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: *mut c_void,
            bitmap_info: u32,
        ) -> *mut c_void;
        fn CGContextSetRGBFillColor(ctx: *mut c_void, r: f64, g: f64, b: f64, a: f64);
        fn CGContextFillRect(ctx: *mut c_void, rect: CGRect);
        fn CGContextSetTextMatrix(ctx: *mut c_void, transform: CGAffineTransform);
        fn CGContextSetTextPosition(ctx: *mut c_void, x: f64, y: f64);
        fn CGContextSetShouldAntialias(ctx: *mut c_void, value: bool);
        fn CGContextSetAllowsAntialiasing(ctx: *mut c_void, value: bool);
        fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *mut c_void;
        fn CGMainDisplayID() -> u32;

        fn CTFontCreateWithName(
            name: *const c_void,
            size: f64,
            matrix: *const c_void,
        ) -> *const c_void;
        fn CTLineCreateWithAttributedString(string: *const c_void) -> *const c_void;
        fn CTLineDraw(line: *const c_void, context: *mut c_void);

        fn CGImageDestinationCreateWithURL(
            url: *const c_void,
            type_id: *const c_void,
            count: usize,
            options: *const c_void,
        ) -> *mut c_void;
        fn CGImageDestinationAddImage(
            dest: *mut c_void,
            image: *mut c_void,
            properties: *const c_void,
        );
        fn CGImageDestinationFinalize(dest: *mut c_void) -> bool;
    }

    const UTF8: u32 = 0x0800_0100;

    struct Cf(*const c_void);

    impl Drop for Cf {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { CFRelease(self.0) }
        }
    }

    pub(super) fn graphics_session_available() -> bool {
        unsafe { CGMainDisplayID() != 0 }
    }

    pub(super) fn render_ocr_sample(path: &Path) -> bool {
        let mut pixels = vec![255u8; WIDTH * HEIGHT * 4];
        let mut owned: Vec<Cf> = Vec::new();
        unsafe {
            let space = CGColorSpaceCreateDeviceRGB();
            if space.is_null() {
                return false;
            }
            owned.push(Cf(space));
            let ctx = CGBitmapContextCreate(
                pixels.as_mut_ptr().cast(),
                WIDTH,
                HEIGHT,
                8,
                WIDTH * 4,
                space,
                1 | (4 << 12),
            );
            if ctx.is_null() {
                return false;
            }
            owned.push(Cf(ctx));
            CGContextSetAllowsAntialiasing(ctx, true);
            CGContextSetShouldAntialias(ctx, true);
            CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
            CGContextFillRect(
                ctx,
                CGRect {
                    origin: CGPoint { x: 0.0, y: 0.0 },
                    size: CGSize {
                        width: WIDTH as f64,
                        height: HEIGHT as f64,
                    },
                },
            );
            let color_components = [0.0, 0.0, 0.0, 1.0];
            let color = CGColorCreate(space, color_components.as_ptr());
            if color.is_null() {
                return false;
            }
            owned.push(Cf(color));
            if !draw_line(
                ctx,
                "ERROR 404 ABC123",
                "Helvetica-Bold",
                108.0,
                70.0,
                250.0,
                color,
            ) {
                return false;
            }
            if !draw_line(ctx, "OCR86", "Helvetica-Bold", 72.0, 70.0, 120.0, color) {
                return false;
            }
            let image = CGBitmapContextCreateImage(ctx);
            if image.is_null() {
                return false;
            }
            owned.push(Cf(image));
            let path_bytes = path.as_os_str().as_encoded_bytes();
            let url = CFURLCreateFromFileSystemRepresentation(
                std::ptr::null(),
                path_bytes.as_ptr(),
                path_bytes.len() as isize,
                0,
            );
            if url.is_null() {
                return false;
            }
            owned.push(Cf(url));
            let png_type = cf_string("public.png");
            if png_type.is_null() {
                return false;
            }
            owned.push(Cf(png_type));
            let dest = CGImageDestinationCreateWithURL(url, png_type, 1, std::ptr::null());
            if dest.is_null() {
                return false;
            }
            owned.push(Cf(dest));
            CGImageDestinationAddImage(dest, image, std::ptr::null());
            CGImageDestinationFinalize(dest) && path.is_file()
        }
    }

    unsafe fn draw_line(
        ctx: *mut c_void,
        text: &str,
        font_name: &str,
        size: f64,
        x: f64,
        y: f64,
        color: *mut c_void,
    ) -> bool {
        unsafe {
            let mut owned = Vec::new();
            let font_name = cf_string(font_name);
            let text = cf_string(text);
            if font_name.is_null() || text.is_null() {
                return false;
            }
            owned.push(Cf(font_name));
            owned.push(Cf(text));
            let font = CTFontCreateWithName(font_name, size, std::ptr::null());
            if font.is_null() {
                return false;
            }
            owned.push(Cf(font));
            let keys = [kCTFontAttributeName, kCTForegroundColorAttributeName];
            let values = [font, color.cast()];
            let attrs = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                2,
                &kCFTypeDictionaryKeyCallBacks,
                &kCFTypeDictionaryValueCallBacks,
            );
            if attrs.is_null() {
                return false;
            }
            owned.push(Cf(attrs));
            let attributed = CFAttributedStringCreate(std::ptr::null(), text, attrs);
            if attributed.is_null() {
                return false;
            }
            owned.push(Cf(attributed));
            let line = CTLineCreateWithAttributedString(attributed);
            if line.is_null() {
                return false;
            }
            owned.push(Cf(line));
            CGContextSetTextMatrix(
                ctx,
                CGAffineTransform {
                    a: 1.0,
                    b: 0.0,
                    c: 0.0,
                    d: 1.0,
                    tx: 0.0,
                    ty: 0.0,
                },
            );
            CGContextSetRGBFillColor(ctx, 0.0, 0.0, 0.0, 1.0);
            CGContextSetTextPosition(ctx, x, y);
            CTLineDraw(line, ctx);
            true
        }
    }

    unsafe fn cf_string(text: &str) -> *const c_void {
        let Ok(c_text) = std::ffi::CString::new(text) else {
            return std::ptr::null();
        };
        unsafe { CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), UTF8) }
    }
}
