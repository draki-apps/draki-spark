//! Clipboard image capture and offline OCR.
//!
//! macOS uses AppKit for pasteboard images and the Vision framework for on-device text
//! recognition. Windows reads the clipboard and uses `Windows.Media.Ocr`, falling back to
//! the `tesseract` CLI. Linux reads `wl-paste` or `xclip` and recognizes text with
//! `tesseract`. Region capture invokes the platform tool directly, with no shell.

use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

/// Reads a PNG image from the system clipboard.
///
/// Returns `None` when the clipboard has no image, the bytes are not a PNG, or this platform
/// has no supported reader.
pub fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::read_clipboard_png()
    }
    #[cfg(target_os = "windows")]
    {
        windows::read_clipboard_png()
    }
    #[cfg(target_os = "linux")]
    {
        linux::read_clipboard_png()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Reads a PNG image from the macOS general pasteboard.
///
/// Delegates to [`read_clipboard_png`]. The macOS AppKit reader is unchanged, and text-only
/// clipboards return immediately.
pub fn read_macos_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    read_clipboard_png()
}

/// Returns the pixel size stored in a PNG `IHDR` chunk.
///
/// The bytes must start with the PNG signature and a 13-byte `IHDR` chunk. Zero dimensions
/// and truncated or malformed headers return `None`.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    const IHDR_LEN: usize = 33;
    if bytes.len() < IHDR_LEN || !bytes.starts_with(SIGNATURE) {
        return None;
    }
    let length = read_be_u32(bytes, 8)?;
    if length != 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = read_be_u32(bytes, 16)?;
    let height = read_be_u32(bytes, 20)?;
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

/// Reports whether an offline OCR backend is available on this platform.
///
/// macOS always has Vision. Linux looks for `tesseract`. Windows accepts Tesseract or the
/// built-in WinRT OCR engine.
pub fn ocr_backend_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux::ocr_backend_available()
    }
    #[cfg(target_os = "windows")]
    {
        windows::ocr_backend_available()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

/// Recognizes text in an image file.
///
/// macOS uses the on-device Vision framework. Windows tries `Windows.Media.Ocr` and then
/// `tesseract`. Linux uses `tesseract`. A missing file is an error on every platform. When no
/// OCR backend is installed on Linux or Windows, this returns an empty string.
pub fn recognize_text_from_image(path: &Path) -> anyhow::Result<String> {
    if !path.is_file() {
        let display = path.display();
        anyhow::bail!("image file does not exist: {display}");
    }
    #[cfg(target_os = "macos")]
    {
        macos::recognize(path)
    }
    #[cfg(target_os = "windows")]
    {
        windows::recognize(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::recognize(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Ok(String::new())
    }
}

/// Runs [`recognize_text_from_image`] on Tokio's blocking pool.
///
/// Cancellation is checked before recognition starts and while the blocking task is joined.
/// Dropping the future does not abort an in-flight OCR request, but a cancelled token yields
/// an empty string instead of waiting. Must be polled inside a Tokio runtime.
pub async fn recognize_text_async(
    path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<String> {
    if cancel.is_cancelled() {
        return Ok(String::new());
    }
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

/// Interactively captures a screen region and writes it to a new temporary PNG.
///
/// Returns `Ok(None)` when the user cancels the selection or `cancel` fires. The caller owns
/// the returned file.
pub async fn capture_screen_region_png(
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    #[cfg(target_os = "macos")]
    {
        capture_macos(unique_png("spark-capture"), cancel).await
    }
    #[cfg(target_os = "linux")]
    {
        linux::capture(unique_png("spark-capture"), cancel).await
    }
    #[cfg(target_os = "windows")]
    {
        windows::capture(unique_png("spark-capture"), cancel).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        anyhow::bail!("interactive screen capture is not supported on this platform");
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn unique_png(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "{prefix}-{}-{nanos}-{sequence}.png",
        std::process::id()
    ))
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn captured_png(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 33];
    let readable = std::io::Read::read_exact(&mut file, &mut header).is_ok();
    drop(file);
    if readable && png_dimensions(&header).is_some() {
        return true;
    }
    let _ = std::fs::remove_file(path);
    false
}

#[cfg(target_os = "macos")]
async fn capture_macos(
    out_path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    use anyhow::Context;

    if cancel.is_cancelled() {
        return Ok(None);
    }
    let mut child = tokio::process::Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x"])
        .arg(&out_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("failed to launch screencapture")?;
    tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = std::fs::remove_file(&out_path);
            Ok(None)
        }
        status = child.wait() => {
            status.context("failed to wait for screencapture")?;
            if cancel.is_cancelled() {
                let _ = std::fs::remove_file(&out_path);
                return Ok(None);
            }
            if captured_png(&out_path) {
                Ok(Some(out_path))
            } else {
                Ok(None)
            }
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

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod command_util {
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    enum TesseractRun {
        Text(String),
        Missing,
        Failed(String),
    }

    pub(crate) fn command_on_path(name: &str) -> bool {
        let Some(path_var) = std::env::var_os("PATH") else {
            return false;
        };
        for directory in std::env::split_paths(&path_var) {
            if directory.join(name).is_file() {
                return true;
            }
            #[cfg(target_os = "windows")]
            if directory.join(format!("{name}.exe")).is_file() {
                return true;
            }
        }
        false
    }

    pub(crate) fn output_with_timeout(
        command: &mut Command,
        timeout: Duration,
    ) -> std::io::Result<std::process::Output> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn()?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stdout_thread = std::thread::spawn(move || drain_pipe(stdout));
        let stderr_thread = std::thread::spawn(move || drain_pipe(stderr));
        let started = std::time::Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "command timed out",
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(err) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(err);
                }
            }
        };
        let stdout = stdout_thread.join().unwrap_or_default();
        let stderr = stderr_thread.join().unwrap_or_default();
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }

    fn drain_pipe(pipe: Option<impl std::io::Read>) -> Vec<u8> {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
        }
        buf
    }

    pub(crate) fn recognize_tesseract(path: &Path) -> anyhow::Result<Option<String>> {
        match run_tesseract(path, "chi_sim+eng") {
            TesseractRun::Text(text) => Ok(Some(text)),
            TesseractRun::Missing => Ok(None),
            TesseractRun::Failed(first) => match run_tesseract(path, "eng") {
                TesseractRun::Text(text) => Ok(Some(text)),
                TesseractRun::Missing => Ok(None),
                TesseractRun::Failed(second) => {
                    anyhow::bail!("tesseract failed: {second} (earlier: {first})")
                }
            },
        }
    }

    fn run_tesseract(path: &Path, lang: &str) -> TesseractRun {
        let mut command = Command::new("tesseract");
        command
            .arg(path)
            .arg("stdout")
            .args(["-l", lang])
            .stdin(Stdio::null());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match output_with_timeout(&mut command, Duration::from_secs(20)) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => TesseractRun::Missing,
            Err(err) => TesseractRun::Failed(err.to_string()),
            Ok(output) if output.status.success() => {
                TesseractRun::Text(normalize_ocr_text(&output.stdout))
            }
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stderr = stderr.trim();
                let status = output.status;
                let detail = if stderr.is_empty() {
                    format!("tesseract exited with {status}")
                } else {
                    format!("tesseract exited with {status}: {stderr}")
                };
                TesseractRun::Failed(detail)
            }
        }
    }

    pub(crate) fn normalize_ocr_text(bytes: &[u8]) -> String {
        let text = decode_output(bytes);
        let text = text.trim_start_matches('\u{feff}');
        let mut lines = Vec::new();
        for line in text.split('\n') {
            let trimmed = line.trim_end_matches('\r').trim();
            if !trimmed.is_empty() {
                lines.push(trimmed.to_string());
            }
        }
        lines.join("\n")
    }

    fn decode_output(bytes: &[u8]) -> String {
        if bytes.starts_with(&[0xFF, 0xFE]) {
            return decode_utf16_le(&bytes[2..]);
        }
        if looks_like_utf16_le(bytes) {
            return decode_utf16_le(bytes);
        }
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn looks_like_utf16_le(bytes: &[u8]) -> bool {
        if bytes.len() < 8 || !bytes.len().is_multiple_of(2) {
            return false;
        }
        let pairs = bytes.len() / 2;
        let zeros = bytes
            .iter()
            .skip(1)
            .step_by(2)
            .filter(|byte| **byte == 0)
            .count();
        zeros * 4 >= pairs * 3
    }

    fn decode_utf16_le(bytes: &[u8]) -> String {
        let (chunks, _) = bytes.as_chunks::<2>();
        let units = chunks
            .iter()
            .map(|chunk| u16::from_le_bytes(*chunk))
            .collect::<Vec<_>>();
        String::from_utf16_lossy(&units)
    }

    #[cfg(target_os = "windows")]
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
}

#[cfg(target_os = "windows")]
mod windows {
    use std::ffi::OsStr;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::Duration;

    use anyhow::Context;
    use tokio_util::sync::CancellationToken;

    use super::command_util;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    const CLIPBOARD_SCRIPT: &str = r"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.Windows.Forms
        Add-Type -AssemblyName System.Drawing
        $img = [System.Windows.Forms.Clipboard]::GetImage()
        if ($null -eq $img) { exit 2 }
        $out = $env:SPARK_CLIP_PNG
        if ([string]::IsNullOrWhiteSpace($out)) { exit 3 }
        $img.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
        $img.Dispose()
        exit 0
    ";

    const OCR_SCRIPT: &str = r"
        $ErrorActionPreference = 'Stop'
        $path = $env:SPARK_OCR_IMAGE_PATH
        if ([string]::IsNullOrWhiteSpace($path)) { exit 2 }
        Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null
        $null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
        $null = [Windows.Storage.FileAccessMode, Windows.Storage, ContentType = WindowsRuntime]
        $null = [Windows.Storage.Streams.IRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]
        $null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
        $null = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
        $null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType = WindowsRuntime]
        $null = [Windows.Media.Ocr.OcrResult, Windows.Media.Ocr, ContentType = WindowsRuntime]
        $asTaskGeneric = $null
        foreach ($method in [System.WindowsRuntimeSystemExtensions].GetMethods()) {
            if ($method.Name -ne 'AsTask') { continue }
            $params = $method.GetParameters()
            if ($params.Length -ne 1) { continue }
            if ($params[0].ParameterType.Name -ne 'IAsyncOperation`1') { continue }
            $asTaskGeneric = $method
            break
        }
        if ($null -eq $asTaskGeneric) { exit 4 }
        $fileOp = [Windows.Storage.StorageFile]::GetFileFromPathAsync($path)
        $fileTask = $asTaskGeneric.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null, @($fileOp))
        $fileTask.Wait() | Out-Null
        if ($fileTask.IsFaulted) { throw $fileTask.Exception }
        $file = $fileTask.Result
        $streamOp = $file.OpenAsync([Windows.Storage.FileAccessMode]::Read)
        $streamTask = $asTaskGeneric.MakeGenericMethod([Windows.Storage.Streams.IRandomAccessStream]).Invoke($null, @($streamOp))
        $streamTask.Wait() | Out-Null
        if ($streamTask.IsFaulted) { throw $streamTask.Exception }
        $stream = $streamTask.Result
        $decoderOp = [Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)
        $decoderTask = $asTaskGeneric.MakeGenericMethod([Windows.Graphics.Imaging.BitmapDecoder]).Invoke($null, @($decoderOp))
        $decoderTask.Wait() | Out-Null
        if ($decoderTask.IsFaulted) { throw $decoderTask.Exception }
        $decoder = $decoderTask.Result
        $bitmapOp = $decoder.GetSoftwareBitmapAsync()
        $bitmapTask = $asTaskGeneric.MakeGenericMethod([Windows.Graphics.Imaging.SoftwareBitmap]).Invoke($null, @($bitmapOp))
        $bitmapTask.Wait() | Out-Null
        if ($bitmapTask.IsFaulted) { throw $bitmapTask.Exception }
        $bitmap = $bitmapTask.Result
        $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
        if ($null -eq $engine) { exit 3 }
        $resultOp = $engine.RecognizeAsync($bitmap)
        $resultTask = $asTaskGeneric.MakeGenericMethod([Windows.Media.Ocr.OcrResult]).Invoke($null, @($resultOp))
        $resultTask.Wait() | Out-Null
        if ($resultTask.IsFaulted) { throw $resultTask.Exception }
        $result = $resultTask.Result
        $lines = New-Object System.Collections.Generic.List[string]
        foreach ($line in $result.Lines) {
            [void]$lines.Add([string]$line.Text)
        }
        $utf8 = New-Object System.Text.UTF8Encoding $false
        $payload = [string]::Join([char]10, $lines.ToArray())
        $bytes = $utf8.GetBytes($payload)
        $stdout = [Console]::OpenStandardOutput()
        $stdout.Write($bytes, 0, $bytes.Length)
        $stdout.Flush()
        exit 0
    ";

    const CAPTURE_SCRIPT: &str = r"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.Windows.Forms
        Add-Type -AssemblyName System.Drawing
        $quote = [char]34
        $signature = '[DllImport(' + $quote + 'user32.dll' + $quote + ')] public static extern uint GetClipboardSequenceNumber();'
        Add-Type -TypeDefinition ('using System; using System.Runtime.InteropServices; public static class SparkClipSeq { ' + $signature + ' }')
        $out = $env:SPARK_CAPTURE_PNG
        if ([string]::IsNullOrWhiteSpace($out)) { exit 3 }
        $start = [SparkClipSeq]::GetClipboardSequenceNumber()
        $deadline = [DateTime]::UtcNow.AddSeconds(20)
        while ([DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Milliseconds 200
            $now = [SparkClipSeq]::GetClipboardSequenceNumber()
            if ($now -eq $start) { continue }
            $img = [System.Windows.Forms.Clipboard]::GetImage()
            if ($null -eq $img) { continue }
            $img.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
            $img.Dispose()
            exit 0
        }
        exit 4
    ";

    const PROBE_SCRIPT: &str = r"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null
        $null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType = WindowsRuntime]
        $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
        if ($null -eq $engine) { exit 3 }
        exit 0
    ";

    struct RemoveFile(PathBuf);

    impl Drop for RemoveFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    pub(crate) fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
        let path = super::unique_png("spark-clip");
        let _remove = RemoveFile(path.clone());
        let output = powershell(
            CLIPBOARD_SCRIPT,
            &[("SPARK_CLIP_PNG", path.as_os_str())],
            Duration::from_secs(2),
        )
        .ok()?;
        if !output.status.success() {
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        let (width, height) = super::png_dimensions(&bytes)?;
        Some((bytes, width, height))
    }

    pub(crate) fn recognize(path: &Path) -> anyhow::Result<String> {
        match recognize_winrt(path) {
            WinRtOcr::Text(text) => Ok(text),
            WinRtOcr::Unavailable => match command_util::recognize_tesseract(path)? {
                Some(text) => Ok(text),
                None => Ok(String::new()),
            },
            WinRtOcr::Failed(err) => match command_util::recognize_tesseract(path) {
                Ok(Some(text)) => Ok(text),
                Ok(None) => Err(err),
                Err(tesseract) => Err(anyhow::anyhow!("{err}; {tesseract}")),
            },
        }
    }

    pub(crate) fn ocr_backend_available() -> bool {
        static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if command_util::command_on_path("tesseract") {
            return true;
        }
        *CACHED.get_or_init(probe_winrt_ocr)
    }

    pub(super) async fn capture(
        out_path: PathBuf,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<PathBuf>> {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let inline = inline_powershell(CAPTURE_SCRIPT);
        debug_assert!(
            !inline.contains('"'),
            "powershell script must not contain double quotes"
        );
        let mut waiter = tokio::process::Command::new("powershell");
        waiter
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command"])
            .arg(&inline)
            .env("SPARK_CAPTURE_PNG", &out_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .creation_flags(CREATE_NO_WINDOW);
        let mut waiter = waiter
            .spawn()
            .context("failed to watch the clipboard for a screen clip")?;
        let mut explorer = match tokio::process::Command::new("explorer.exe")
            .arg("ms-screenclip:")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                let _ = waiter.start_kill();
                let _ = waiter.wait().await;
                let _ = std::fs::remove_file(&out_path);
                return Err(err).context("failed to launch screen clip");
            }
        };
        drop(tokio::spawn(async move {
            let _ = explorer.wait().await;
        }));
        let status = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                let _ = waiter.start_kill();
                let _ = waiter.wait().await;
                let _ = std::fs::remove_file(&out_path);
                return Ok(None);
            }
            _ = tokio::time::sleep(Duration::from_secs(21)) => {
                let _ = waiter.start_kill();
                let _ = waiter.wait().await;
                let _ = std::fs::remove_file(&out_path);
                return Ok(None);
            }
            status = waiter.wait() => status.context("failed to wait for screen clip")?,
        };
        if status.code() == Some(0) && super::captured_png(&out_path) {
            return Ok(Some(out_path));
        }
        let _ = std::fs::remove_file(&out_path);
        if status.code() == Some(4) || status.code().is_none() {
            return Ok(None);
        }
        anyhow::bail!("screen clip capture failed with status {status}")
    }

    enum WinRtOcr {
        Text(String),
        Unavailable,
        Failed(anyhow::Error),
    }

    fn recognize_winrt(path: &Path) -> WinRtOcr {
        let output = match powershell(
            OCR_SCRIPT,
            &[("SPARK_OCR_IMAGE_PATH", path.as_os_str())],
            Duration::from_secs(25),
        ) {
            Ok(output) => output,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return WinRtOcr::Unavailable,
            Err(err) => return WinRtOcr::Failed(anyhow::anyhow!("Windows OCR failed: {err}")),
        };
        if output.status.success() {
            return WinRtOcr::Text(command_util::normalize_ocr_text(&output.stdout));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let combined = format!("{stderr} {stdout}");
        if winrt_unavailable(output.status.code(), &combined) {
            return WinRtOcr::Unavailable;
        }
        let detail = stderr.trim();
        let code = output.status.code().unwrap_or(-1);
        WinRtOcr::Failed(anyhow::anyhow!("Windows OCR failed ({code}): {detail}"))
    }

    fn winrt_unavailable(code: Option<i32>, text: &str) -> bool {
        if matches!(code, Some(3 | 4)) {
            return true;
        }
        let lower = text.to_ascii_lowercase();
        lower.contains("unable to find type")
            || lower.contains("cannot find type")
            || lower.contains("class not registered")
            || lower.contains("0x80040154")
    }

    fn probe_winrt_ocr() -> bool {
        powershell(PROBE_SCRIPT, &[], Duration::from_secs(5))
            .ok()
            .is_some_and(|output| output.status.success())
    }

    fn powershell(
        script: &str,
        env: &[(&str, &OsStr)],
        timeout: Duration,
    ) -> std::io::Result<std::process::Output> {
        let inline = inline_powershell(script);
        debug_assert!(
            !inline.contains('"'),
            "powershell script must not contain double quotes"
        );
        let mut command = std::process::Command::new("powershell");
        command
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command"])
            .arg(&inline)
            .stdin(Stdio::null());
        for (key, value) in env {
            command.env(key, value);
        }
        command.creation_flags(CREATE_NO_WINDOW);
        command_util::output_with_timeout(&mut command, timeout)
    }

    fn inline_powershell(script: &str) -> String {
        script
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::Duration;

    use anyhow::Context;
    use tokio_util::sync::CancellationToken;

    use super::command_util;

    pub(crate) fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        if (wayland || command_util::command_on_path("wl-paste"))
            && let Some(image) = read_wl_paste()
        {
            return Some(image);
        }
        read_xclip()
    }

    pub(crate) fn recognize(path: &Path) -> anyhow::Result<String> {
        match command_util::recognize_tesseract(path)? {
            Some(text) => Ok(text),
            None => Ok(String::new()),
        }
    }

    pub(crate) fn ocr_backend_available() -> bool {
        command_util::command_on_path("tesseract")
    }

    pub(super) async fn capture(
        out_path: PathBuf,
        cancel: CancellationToken,
    ) -> anyhow::Result<Option<PathBuf>> {
        if cancel.is_cancelled() {
            return Ok(None);
        }
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let x11 = std::env::var_os("DISPLAY").is_some();
        let mut shots = Vec::new();
        if wayland || !x11 {
            shots.push(Shot::Grim);
        }
        shots.extend([Shot::Spectacle, Shot::Gnome, Shot::Xfce, Shot::Import]);
        let mut attempted = false;
        let mut last_failure = None;
        for shot in shots {
            if cancel.is_cancelled() {
                let _ = std::fs::remove_file(&out_path);
                return Ok(None);
            }
            match run_shot(shot, &out_path, &cancel).await? {
                CaptureResult::Saved(path) => return Ok(Some(path)),
                CaptureResult::Cancelled => return Ok(None),
                CaptureResult::Unavailable => {}
                CaptureResult::Failed(message) => {
                    attempted = true;
                    last_failure = Some(message);
                }
            }
        }
        let _ = std::fs::remove_file(&out_path);
        if !attempted {
            let session = if wayland {
                "Wayland"
            } else if x11 {
                "X11"
            } else {
                "headless"
            };
            anyhow::bail!(
                "no screenshot tool is installed for {session}; install one of: grim and slurp (Wayland), spectacle, gnome-screenshot, xfce4-screenshooter, or ImageMagick import"
            );
        }
        if let Some(message) = last_failure {
            anyhow::bail!("screen capture failed: {message}");
        }
        Ok(None)
    }

    #[derive(Clone, Copy)]
    enum Shot {
        Grim,
        Spectacle,
        Gnome,
        Xfce,
        Import,
    }

    enum CaptureResult {
        Saved(PathBuf),
        Cancelled,
        Unavailable,
        Failed(String),
    }

    fn read_wl_paste() -> Option<(Vec<u8>, u32, u32)> {
        let mut command = std::process::Command::new("wl-paste");
        command
            .args(["--no-newline", "--type", "image/png"])
            .stdin(Stdio::null());
        read_png_command(&mut command)
    }

    fn read_xclip() -> Option<(Vec<u8>, u32, u32)> {
        let mut command = std::process::Command::new("xclip");
        command
            .args(["-selection", "clipboard", "-t", "image/png", "-o"])
            .stdin(Stdio::null());
        read_png_command(&mut command)
    }

    fn read_png_command(command: &mut std::process::Command) -> Option<(Vec<u8>, u32, u32)> {
        let output =
            command_util::output_with_timeout(command, Duration::from_millis(1500)).ok()?;
        if !output.status.success() {
            return None;
        }
        let (width, height) = super::png_dimensions(&output.stdout)?;
        Some((output.stdout, width, height))
    }

    async fn run_shot(
        shot: Shot,
        out_path: &Path,
        cancel: &CancellationToken,
    ) -> anyhow::Result<CaptureResult> {
        if !shot_available(shot) {
            return Ok(CaptureResult::Unavailable);
        }
        match shot {
            Shot::Grim => capture_grim(out_path, cancel).await,
            Shot::Spectacle => {
                let mut command = tokio::process::Command::new("spectacle");
                command.args(["-r", "-b", "-n", "-o"]).arg(out_path);
                run_interactive(command, out_path, cancel, "spectacle").await
            }
            Shot::Gnome => {
                let mut command = tokio::process::Command::new("gnome-screenshot");
                command.args(["-a", "-f"]).arg(out_path);
                run_interactive(command, out_path, cancel, "gnome-screenshot").await
            }
            Shot::Xfce => {
                let mut command = tokio::process::Command::new("xfce4-screenshooter");
                command.args(["-r", "-s"]).arg(out_path);
                run_interactive(command, out_path, cancel, "xfce4-screenshooter").await
            }
            Shot::Import => {
                let mut command = tokio::process::Command::new("import");
                command.arg(out_path);
                run_interactive(command, out_path, cancel, "import").await
            }
        }
    }

    fn shot_available(shot: Shot) -> bool {
        match shot {
            Shot::Grim => {
                command_util::command_on_path("grim") && command_util::command_on_path("slurp")
            }
            Shot::Spectacle => command_util::command_on_path("spectacle"),
            Shot::Gnome => command_util::command_on_path("gnome-screenshot"),
            Shot::Xfce => command_util::command_on_path("xfce4-screenshooter"),
            Shot::Import => command_util::command_on_path("import"),
        }
    }

    async fn capture_grim(
        out_path: &Path,
        cancel: &CancellationToken,
    ) -> anyhow::Result<CaptureResult> {
        let mut command = tokio::process::Command::new("slurp");
        let ended = run_child(&mut command, cancel).await?;
        let collected = match ended {
            ChildEnd::Missing => return Ok(CaptureResult::Unavailable),
            ChildEnd::Cancelled => {
                let _ = std::fs::remove_file(out_path);
                return Ok(CaptureResult::Cancelled);
            }
            ChildEnd::Finished(collected) => collected,
        };
        let geometry = String::from_utf8_lossy(&collected.stdout);
        let geometry = geometry.lines().next().unwrap_or_default().trim();
        if collected.status.success()
            && !geometry.is_empty()
            && !geometry.starts_with('-')
            && !geometry.contains('\0')
        {
            let mut grim = tokio::process::Command::new("grim");
            grim.arg("-g").arg(geometry).arg(out_path);
            let ended = run_child(&mut grim, cancel).await?;
            return match ended {
                ChildEnd::Cancelled => {
                    let _ = std::fs::remove_file(out_path);
                    Ok(CaptureResult::Cancelled)
                }
                ChildEnd::Finished(_) if super::captured_png(out_path) => {
                    Ok(CaptureResult::Saved(out_path.to_path_buf()))
                }
                ChildEnd::Missing => Ok(CaptureResult::Failed("grim is not installed".to_string())),
                ChildEnd::Finished(grim_result) => {
                    let detail = String::from_utf8_lossy(&grim_result.stderr);
                    let detail = detail.trim();
                    let status = grim_result.status;
                    let message = if detail.is_empty() {
                        format!("grim exited with {status}")
                    } else {
                        format!("grim: {detail}")
                    };
                    Ok(CaptureResult::Failed(message))
                }
            };
        }
        let detail = String::from_utf8_lossy(&collected.stderr);
        let detail = detail.trim();
        if collected.elapsed < Duration::from_millis(500) && !detail.is_empty() {
            return Ok(CaptureResult::Failed(format!("slurp: {detail}")));
        }
        let _ = std::fs::remove_file(out_path);
        Ok(CaptureResult::Cancelled)
    }

    async fn run_interactive(
        mut command: tokio::process::Command,
        out_path: &Path,
        cancel: &CancellationToken,
        name: &str,
    ) -> anyhow::Result<CaptureResult> {
        let ended = run_child(&mut command, cancel).await?;
        Ok(match ended {
            ChildEnd::Missing => CaptureResult::Unavailable,
            ChildEnd::Cancelled => {
                let _ = std::fs::remove_file(out_path);
                CaptureResult::Cancelled
            }
            ChildEnd::Finished(collected) => {
                if super::captured_png(out_path) {
                    CaptureResult::Saved(out_path.to_path_buf())
                } else if collected.elapsed < Duration::from_millis(500) {
                    let detail = String::from_utf8_lossy(&collected.stderr);
                    let detail = detail.trim();
                    let status = collected.status;
                    let message = if detail.is_empty() {
                        format!("{name} exited with {status}")
                    } else {
                        format!("{name}: {detail}")
                    };
                    CaptureResult::Failed(message)
                } else {
                    let _ = std::fs::remove_file(out_path);
                    CaptureResult::Cancelled
                }
            }
        })
    }

    struct Collected {
        status: std::process::ExitStatus,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
        elapsed: Duration,
    }

    enum ChildEnd {
        Finished(Collected),
        Cancelled,
        Missing,
    }

    async fn run_child(
        command: &mut tokio::process::Command,
        cancel: &CancellationToken,
    ) -> anyhow::Result<ChildEnd> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ChildEnd::Missing);
            }
            Err(err) => return Err(err.into()),
        };
        let started = std::time::Instant::now();
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let stdout_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout_pipe {
                let _ = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buf).await;
            }
            buf
        });
        let stderr_task = tokio::spawn(async move {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr_pipe {
                let _ = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buf).await;
            }
            buf
        });
        let status = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                stdout_task.abort();
                stderr_task.abort();
                let _ = child.start_kill();
                let _ = child.wait().await;
                return Ok(ChildEnd::Cancelled);
            }
            status = child.wait() => status.context("failed to wait for screenshot tool")?,
        };
        let stdout = stdout_task.await.unwrap_or_default();
        let stderr = stderr_task.await.unwrap_or_default();
        if cancel.is_cancelled() {
            return Ok(ChildEnd::Cancelled);
        }
        Ok(ChildEnd::Finished(Collected {
            status,
            stdout,
            stderr,
            elapsed: started.elapsed(),
        }))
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
                assert_eq!(png_dimensions(&bytes), Some((width, height)));
            }
        }
    }

    #[test]
    fn png_dimensions_reads_big_endian_ihdr() {
        let png = sample_png(0x1234, 0x00AB);
        assert_eq!(png_dimensions(&png), Some((0x1234, 0x00AB)));
        assert_eq!(png.len(), 33);
    }

    #[test]
    fn png_dimensions_rejects_truncated_bad_magic_and_zero_dimensions() {
        let png = sample_png(32, 16);
        assert_eq!(png_dimensions(&png[..png.len() - 1]), None);
        assert_eq!(png_dimensions(&png[..8]), None);
        assert_eq!(png_dimensions(b""), None);

        let mut bad_magic = png.clone();
        bad_magic[0] = 0;
        assert_eq!(png_dimensions(&bad_magic), None);

        let mut bad_length = png.clone();
        bad_length[8..12].copy_from_slice(&12u32.to_be_bytes());
        assert_eq!(png_dimensions(&bad_length), None);

        let mut bad_type = png.clone();
        bad_type[12..16].copy_from_slice(b"IHDX");
        assert_eq!(png_dimensions(&bad_type), None);

        assert_eq!(png_dimensions(&sample_png(0, 10)), None);
        assert_eq!(png_dimensions(&sample_png(10, 0)), None);
    }

    #[test]
    fn ocr_backend_available_is_consistent() {
        let first = ocr_backend_available();
        let second = ocr_backend_available();
        assert_eq!(first, second);
        #[cfg(target_os = "macos")]
        assert!(first, "macOS Vision OCR is always available");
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

    #[tokio::test]
    async fn cancelled_capture_returns_none() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let captured = capture_screen_region_png(cancel)
            .await
            .expect("cancelled capture");
        assert!(captured.is_none());
    }

    #[test]
    fn recognize_text_from_rendered_png_offline() {
        let missing = recognize_text_from_image(Path::new("missing.png"));
        assert!(
            missing.is_err(),
            "missing image should error on every platform"
        );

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

    fn sample_png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 2, 0, 0, 0]);
        bytes.extend_from_slice(&0u32.to_be_bytes());
        bytes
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
