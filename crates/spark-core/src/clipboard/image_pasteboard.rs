use std::path::Path;

use anyhow::Context;

pub(super) fn write_png_to_os_clipboard(path: &Path) -> anyhow::Result<()> {
    if !path.is_file() {
        anyhow::bail!("clipboard image file does not exist");
    }
    let bytes = std::fs::read(path).context("failed to read clipboard PNG")?;
    if crate::ocr::png_dimensions(&bytes).is_none() {
        anyhow::bail!("clipboard image is not a valid PNG");
    }
    #[cfg(target_os = "macos")]
    {
        macos::write_png(&bytes)
    }
    #[cfg(target_os = "windows")]
    {
        let _ = bytes;
        windows::write_png_file(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::write_png_file(path, &bytes)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = bytes;
        anyhow::bail!("image clipboard write is not supported on this platform")
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CStr, c_char, c_void};

    #[cfg(target_arch = "aarch64")]
    type ObjcBool = bool;
    #[cfg(not(target_arch = "aarch64"))]
    type ObjcBool = i8;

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
        static _dispatch_main_q: c_void;
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    pub(super) fn write_png(bytes: &[u8]) -> anyhow::Result<()> {
        let ok = run_on_main(|| unsafe {
            let pool = objc_autoreleasePoolPush();
            let written = write_png_in_pool(bytes);
            if !pool.is_null() {
                objc_autoreleasePoolPop(pool);
            }
            written
        });
        if ok {
            Ok(())
        } else {
            anyhow::bail!("failed to write PNG data to NSPasteboard")
        }
    }

    fn run_on_main<T, F: FnOnce() -> T>(work: F) -> T {
        if unsafe { pthread_main_np() != 0 } {
            return work();
        }
        struct Job<F, T> {
            work: Option<F>,
            out: Option<T>,
        }
        unsafe extern "C" fn trampoline<F: FnOnce() -> T, T>(ctx: *mut c_void) {
            if ctx.is_null() {
                return;
            }
            let job = unsafe { &mut *ctx.cast::<Job<F, T>>() };
            if let Some(work) = job.work.take() {
                job.out = Some(work());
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
        job.out.expect("main queue pasteboard write completed")
    }

    unsafe fn write_png_in_pool(bytes: &[u8]) -> bool {
        let pb_cls = unsafe { objc_getClass(c"NSPasteboard".as_ptr()) };
        let data_cls = unsafe { objc_getClass(c"NSData".as_ptr()) };
        let str_cls = unsafe { objc_getClass(c"NSString".as_ptr()) };
        if pb_cls.is_null() || data_cls.is_null() || str_cls.is_null() {
            return false;
        }
        type Send0 = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        type Send0Isize = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
        type SendBytes =
            unsafe extern "C" fn(*mut c_void, *const c_void, *const c_void, usize) -> *mut c_void;
        type SendCStr =
            unsafe extern "C" fn(*mut c_void, *const c_void, *const c_char) -> *mut c_void;
        type SendSet =
            unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, *mut c_void) -> ObjcBool;

        let addr = objc_msgSend as *const ();
        let send0: Send0 = unsafe { std::mem::transmute(addr) };
        let send0_isize: Send0Isize = unsafe { std::mem::transmute(addr) };
        let send_bytes: SendBytes = unsafe { std::mem::transmute(addr) };
        let send_cstr: SendCStr = unsafe { std::mem::transmute(addr) };
        let send_set: SendSet = unsafe { std::mem::transmute(addr) };
        let sel = |s: &CStr| unsafe { sel_registerName(s.as_ptr()) };

        let pb = unsafe { send0(pb_cls, sel(c"generalPasteboard")) };
        if pb.is_null() {
            return false;
        }
        let _ = unsafe { send0_isize(pb, sel(c"clearContents")) };
        let ns_data = unsafe {
            send_bytes(
                data_cls,
                sel(c"dataWithBytes:length:"),
                bytes.as_ptr().cast(),
                bytes.len(),
            )
        };
        let png_uti = unsafe {
            send_cstr(
                str_cls,
                sel(c"stringWithUTF8String:"),
                c"public.png".as_ptr(),
            )
        };
        if ns_data.is_null() || png_uti.is_null() {
            return false;
        }
        let res = unsafe { send_set(pb, sel(c"setData:forType:"), ns_data, png_uti) };
        #[cfg(target_arch = "aarch64")]
        {
            res
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            res != 0
        }
    }
}

#[cfg(target_os = "windows")]
mod windows {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use anyhow::Context;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Windows.Forms; Add-Type -AssemblyName System.Drawing; $p = $env:SPARK_CLIP_PNG; if ([string]::IsNullOrWhiteSpace($p) -or -not (Test-Path -LiteralPath $p)) { exit 2 }; $b = [System.IO.File]::ReadAllBytes($p); $ms = New-Object System.IO.MemoryStream(,$b); $img = [System.Drawing.Image]::FromStream($ms); $obj = New-Object System.Windows.Forms.DataObject; $obj.SetImage($img); $obj.SetData('PNG', $false, (New-Object System.IO.MemoryStream(,$b))); [System.Windows.Forms.Clipboard]::SetDataObject($obj, $true); $img.Dispose(); exit 0";

    pub(super) fn write_png_file(path: &Path) -> anyhow::Result<()> {
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT])
            .env("SPARK_CLIP_PNG", path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .context("failed to invoke Windows clipboard helper")?;
        if status.success() {
            Ok(())
        } else {
            anyhow::bail!("Windows PNG clipboard write exited with {status}")
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::Write;
    use std::path::Path;
    use std::process::{Command, Stdio};

    use anyhow::Context;

    pub(super) fn write_png_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && let Ok(mut child) = Command::new("wl-copy")
                .args(["--type", "image/png"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(bytes);
            }
            if let Ok(status) = child.wait()
                && status.success()
            {
                return Ok(());
            }
        }
        let status = Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "image/png", "-i"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("failed to write PNG to Linux clipboard (install wl-copy or xclip)")?;
        if status.success() {
            Ok(())
        } else {
            anyhow::bail!("xclip exited with {status}")
        }
    }
}
