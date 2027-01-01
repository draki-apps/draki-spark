//! Detects a running browser without launching it.

use std::ffi::{CStr, CString, c_char, c_void};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PGREP_TIMEOUT: Duration = Duration::from_millis(500);

pub(crate) fn is_running(bundle_id: &str, app_name: &str) -> bool {
    match ns_bundle_is_running(bundle_id) {
        Some(running) => running,
        None => process_name_is_running(app_name),
    }
}

fn process_name_is_running(app_name: &str) -> bool {
    if app_name.is_empty()
        || app_name.contains('\0')
        || !app_name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ')
    {
        return false;
    }
    let mut command = Command::new("/usr/bin/pgrep");
    command
        .args(["-x", app_name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    status_with_timeout(&mut command, PGREP_TIMEOUT).is_some_and(|status| status.success())
}

fn status_with_timeout(command: &mut Command, timeout: Duration) -> Option<ExitStatus> {
    let mut child = command.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(5)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn ns_bundle_is_running(bundle_id: &str) -> Option<bool> {
    let appkit_version = unsafe { NSAppKitVersionNumber };
    if appkit_version <= 0.0 {
        return None;
    }
    let bundle = CString::new(bundle_id).ok()?;
    unsafe {
        let _pool = AutoreleasePool::new()?;
        let class = class(c"NSRunningApplication")?;
        let bundle_text = ns_string(bundle.as_ptr())?;
        let apps = msg1(
            class,
            sel(c"runningApplicationsWithBundleIdentifier:"),
            bundle_text,
        );
        if apps.is_null() {
            return None;
        }
        let count = msg0_usize(apps, sel(c"count"));
        if count == 0 {
            return Some(false);
        }
        if count > 64 {
            return None;
        }
        let app = msg_index(apps, sel(c"objectAtIndex:"), 0);
        if app.is_null() {
            return None;
        }
        let actual = ns_utf8(msg0(app, sel(c"bundleIdentifier")))?;
        Some(actual.eq_ignore_ascii_case(bundle_id))
    }
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Option<Self> {
        let pool = unsafe { objc_autoreleasePoolPush() };
        if pool.is_null() {
            None
        } else {
            Some(Self(pool))
        }
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe { objc_autoreleasePoolPop(self.0) };
    }
}

unsafe fn class(name: &CStr) -> Option<*mut c_void> {
    unsafe {
        let value = objc_getClass(name.as_ptr());
        if value.is_null() { None } else { Some(value) }
    }
}

fn sel(name: &CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn ns_string(bytes: *const c_char) -> Option<*mut c_void> {
    unsafe {
        let value = msg_cstr(class(c"NSString")?, sel(c"stringWithUTF8String:"), bytes);
        if value.is_null() { None } else { Some(value) }
    }
}

unsafe fn ns_utf8(value: *mut c_void) -> Option<String> {
    unsafe {
        if value.is_null() {
            return None;
        }
        let ptr = msg0(value, sel(c"UTF8String")) as *const c_char;
        if ptr.is_null() {
            return None;
        }
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }
}

unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

unsafe fn msg0_usize(recv: *mut c_void, selector: *const c_void) -> usize {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector)
    }
}

unsafe fn msg1(recv: *mut c_void, selector: *const c_void, arg: *mut c_void) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg)
    }
}

unsafe fn msg_cstr(recv: *mut c_void, selector: *const c_void, arg: *const c_char) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, *const c_char) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, arg)
    }
}

unsafe fn msg_index(recv: *mut c_void, selector: *const c_void, index: usize) -> *mut c_void {
    unsafe {
        type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
        let func: Func = std::mem::transmute(objc_msgSend as *const ());
        func(recv, selector, index)
    }
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSAppKitVersionNumber: f64;
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pgrep_timeout_kills_hung_command_and_fast_command_returns_status() {
        assert_eq!(PGREP_TIMEOUT, Duration::from_millis(500));
        let mut fast = Command::new("/usr/bin/true");
        fast.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        assert!(status_with_timeout(&mut fast, PGREP_TIMEOUT).is_some_and(|s| s.success()));

        let mut slow = Command::new("/bin/sleep");
        slow.arg("5")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let started = Instant::now();
        assert!(status_with_timeout(&mut slow, Duration::from_millis(50)).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
