use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Mutex;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

pub(in crate::runtime_bridge) use spark_core::clipboard::pasteboard_text_due;

#[cfg(test)]
static TEST_PASTEBOARD_CONCEALED: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(in crate::runtime_bridge) fn set_test_pasteboard_concealed(concealed: bool) {
    TEST_PASTEBOARD_CONCEALED.store(concealed, Ordering::SeqCst);
}

#[cfg(test)]
static TEST_COPIED_PNG: Mutex<Option<(PathBuf, Vec<u8>)>> = Mutex::new(None);

#[cfg(test)]
pub(in crate::runtime_bridge) fn take_test_copied_png() -> Option<(PathBuf, Vec<u8>)> {
    super::triggers::lock_mutex(&TEST_COPIED_PNG).take()
}

pub(in crate::runtime_bridge) fn pasteboard_is_concealed() -> bool {
    #[cfg(test)]
    {
        TEST_PASTEBOARD_CONCEALED.load(Ordering::SeqCst)
    }
    #[cfg(all(target_os = "macos", not(test)))]
    {
        macos_pasteboard::is_concealed_or_transient()
    }
    #[cfg(all(target_os = "windows", not(test)))]
    {
        windows_pasteboard::is_concealed_or_transient()
    }
    #[cfg(all(not(any(target_os = "macos", target_os = "windows")), not(test)))]
    {
        false
    }
}

pub(in crate::runtime_bridge) fn write_clipboard_png_file(path: &Path) -> anyhow::Result<()> {
    #[cfg(test)]
    {
        if !path.is_file() {
            anyhow::bail!("clipboard image file does not exist");
        }
        let bytes = std::fs::read(path)?;
        if spark_core::ocr::png_dimensions(&bytes).is_none() {
            anyhow::bail!("clipboard image is not a valid PNG");
        }
        *super::triggers::lock_mutex(&TEST_COPIED_PNG) = Some((path.to_path_buf(), bytes));
        Ok(())
    }
    #[cfg(not(test))]
    {
        spark_core::ClipboardStore::write_png_to_os_clipboard(path)
    }
}

#[cfg(target_os = "macos")]
pub(in crate::runtime_bridge) mod macos_pasteboard {
    use std::ffi::{CStr, c_char, c_void};

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn pthread_main_np() -> i32;
        #[cfg_attr(test, allow(dead_code))]
        static _dispatch_main_q: c_void;
        #[cfg_attr(test, allow(dead_code))]
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    #[cfg(not(test))]
    fn run_on_main<T, F: FnOnce() -> T>(work: F) -> T {
        if unsafe { pthread_main_np() != 0 } {
            return work();
        }
        struct Job<F, T> {
            work: Option<F>,
            out: Option<T>,
        }
        unsafe extern "C" fn trampoline<F: FnOnce() -> T, T>(ctx: *mut c_void) {
            if !ctx.is_null()
                && let Some(work) = unsafe { (*ctx.cast::<Job<F, T>>()).work.take() }
            {
                unsafe { (*ctx.cast::<Job<F, T>>()).out = Some(work()) };
            }
        }
        let mut job = Job {
            work: Some(work),
            out: None,
        };
        unsafe {
            let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_sync_f(
                queue,
                (&mut job as *mut Job<F, T>).cast(),
                trampoline::<F, T>,
            );
        }
        job.out.expect("main queue pasteboard read completed")
    }

    pub(in crate::runtime_bridge) fn change_count() -> Option<isize> {
        #[cfg(test)]
        {
            (unsafe { pthread_main_np() != 0 })
                .then(|| with_pool(|| unsafe { read_change_count_in_pool() }))
                .flatten()
        }
        #[cfg(not(test))]
        {
            run_on_main(|| with_pool(|| unsafe { read_change_count_in_pool() }))
        }
    }

    #[cfg(not(test))]
    pub(super) fn is_concealed_or_transient() -> bool {
        run_on_main(|| with_pool(|| unsafe { read_concealed_in_pool() }))
    }

    fn with_pool<T>(work: impl FnOnce() -> T) -> T {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let out = work();
            if !pool.is_null() {
                objc_autoreleasePoolPop(pool);
            }
            out
        }
    }

    unsafe fn general_pasteboard() -> Option<*mut c_void> {
        let cls = unsafe { objc_getClass(c"NSPasteboard".as_ptr()) };
        if cls.is_null() {
            return None;
        }
        let pb = unsafe { send0(cls, sel(c"generalPasteboard")) };
        (!pb.is_null()).then_some(pb)
    }

    unsafe fn read_change_count_in_pool() -> Option<isize> {
        let pb = unsafe { general_pasteboard()? };
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
        let msg: Msg = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        Some(unsafe { msg(pb, sel(c"changeCount")) })
    }

    #[cfg_attr(test, allow(dead_code))]
    unsafe fn read_concealed_in_pool() -> bool {
        let Some(pb) = (unsafe { general_pasteboard() }) else {
            return false;
        };
        let types = unsafe { send0(pb, sel(c"types")) };
        if types.is_null() {
            return false;
        }
        type CountMsg = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
        type AtMsg = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
        let count_msg: CountMsg = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        let at_msg: AtMsg = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        let count = unsafe { count_msg(types, sel(c"count")) };
        let object_at = sel(c"objectAtIndex:");
        let utf8_sel = sel(c"UTF8String");
        for index in 0..count {
            let item = unsafe { at_msg(types, object_at, index) };
            if item.is_null() {
                continue;
            }
            let raw = unsafe { send0(item, utf8_sel).cast::<c_char>() };
            if !raw.is_null()
                && spark_core::clipboard::is_excluded_macos_pasteboard_type(
                    &unsafe { CStr::from_ptr(raw) }.to_string_lossy(),
                )
            {
                return true;
            }
        }
        false
    }

    fn sel(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn send0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let msg: Msg = unsafe { std::mem::transmute(objc_msgSend as *const ()) };
        unsafe { msg(recv, selector) }
    }
}

#[cfg(all(target_os = "windows", not(test)))]
mod windows_pasteboard {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use std::time::Duration;

    use spark_core::clipboard::{
        WINDOWS_CAN_INCLUDE_HISTORY_FORMAT, WINDOWS_EXCLUDE_MONITOR_FORMAT,
        is_excluded_windows_clipboard,
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
        fn OpenClipboard(hwnd_new_owner: *mut c_void) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(hmem: *mut c_void) -> i32;
        fn GlobalSize(hmem: *mut c_void) -> usize;
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    fn format_ids() -> (u32, u32) {
        static IDS: OnceLock<(u32, u32)> = OnceLock::new();
        *IDS.get_or_init(|| {
            let reg = |name: &str| -> u32 {
                let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                unsafe { RegisterClipboardFormatW(wide.as_ptr()) }
            };
            (
                reg(WINDOWS_EXCLUDE_MONITOR_FORMAT),
                reg(WINDOWS_CAN_INCLUDE_HISTORY_FORMAT),
            )
        })
    }

    pub(super) fn is_concealed_or_transient() -> bool {
        let (exclude_fmt, history_fmt) = format_ids();
        if exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt) != 0 } {
            return true;
        }
        if history_fmt == 0 || unsafe { IsClipboardFormatAvailable(history_fmt) == 0 } {
            return false;
        }
        let mut opened = false;
        for _ in 0..3 {
            if unsafe { OpenClipboard(std::ptr::null_mut()) != 0 } {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if !opened {
            return true;
        }
        let _guard = ClipboardGuard;
        let handle = unsafe { GetClipboardData(history_fmt) };
        if handle.is_null() {
            return true;
        }
        let size = unsafe { GlobalSize(handle) }.min(16);
        let ptr = unsafe { GlobalLock(handle) }.cast::<u8>();
        if ptr.is_null() {
            return true;
        }
        let mut buf = [0u8; 16];
        unsafe {
            std::ptr::copy_nonoverlapping(ptr, buf.as_mut_ptr(), size);
            let _ = GlobalUnlock(handle);
        }
        is_excluded_windows_clipboard(false, Some(&buf[..size]))
    }
}

#[cfg(test)]
mod pasteboard_tests {
    use super::*;
    use spark_core::clipboard::{
        has_excluded_macos_pasteboard_type, is_excluded_windows_clipboard,
    };

    #[test]
    fn pasteboard_predicates_filter_concealed_markers_cross_platform() {
        assert!(has_excluded_macos_pasteboard_type([
            "public.utf8-plain-text",
            "org.nspasteboard.ConcealedType",
        ]));
        assert!(has_excluded_macos_pasteboard_type([
            "org.nspasteboard.TransientType",
        ]));
        assert!(has_excluded_macos_pasteboard_type([
            "org.nspasteboard.AutoGeneratedType",
        ]));
        assert!(!has_excluded_macos_pasteboard_type(["public.png"]));
        assert!(is_excluded_windows_clipboard(true, None));
        assert!(is_excluded_windows_clipboard(
            false,
            Some(&0u32.to_le_bytes())
        ));
        assert!(!is_excluded_windows_clipboard(
            false,
            Some(&1u32.to_le_bytes())
        ));
        assert!(!pasteboard_text_due(Some(4), Some(4)));
        assert!(pasteboard_text_due(Some(4), Some(5)));
    }
}
