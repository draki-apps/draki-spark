//! macOS TCC probes and System Settings deep links.
//!
//! Status checks never raise a modal dialog. Explicit requests may prompt, then open the pane.

use std::ffi::c_void;
use std::process::{Command, Stdio};

use super::{OsPermissionStatus, PermissionState, localized_permission_card};

const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const AUTOMATION_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation";
const FULL_DISK_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
const SCREEN_CAPTURE_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: *const c_void;
    fn CFDictionaryCreateMutable(
        allocator: *const c_void,
        capacity: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *mut c_void;
    fn CFDictionarySetValue(dict: *mut c_void, key: *const c_void, value: *const c_void);
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub(super) fn list_permissions() -> Vec<OsPermissionStatus> {
    vec![
        localized_permission_card(
            "accessibility",
            "accessibility",
            accessibility_status(),
            ACCESSIBILITY_URL,
        ),
        localized_permission_card(
            "automation",
            "automation",
            PermissionState::Unknown,
            AUTOMATION_URL,
        ),
        localized_permission_card(
            "full_disk_access",
            "fullDiskAccess",
            full_disk_access_status(),
            FULL_DISK_URL,
        ),
        localized_permission_card(
            "screen_recording",
            "screenRecording",
            screen_recording_status(),
            SCREEN_CAPTURE_URL,
        ),
    ]
}

pub(super) fn request_permission(id: &str) -> anyhow::Result<String> {
    let (url, label) = match id {
        "accessibility" => {
            prompt_accessibility();
            (ACCESSIBILITY_URL, "Opened Accessibility settings")
        }
        "automation" => (AUTOMATION_URL, "Opened Automation settings"),
        "full_disk_access" => (FULL_DISK_URL, "Opened Full Disk Access settings"),
        "screen_recording" => {
            // SAFETY: CoreGraphics C function requesting screen capture consent.
            unsafe {
                let _ = CGRequestScreenCaptureAccess();
            }
            (SCREEN_CAPTURE_URL, "Opened Screen Recording settings")
        }
        other => anyhow::bail!("unknown permission `{other}`"),
    };
    open_settings_url(url)?;
    Ok(label.to_string())
}

fn accessibility_status() -> PermissionState {
    // SAFETY: Querying current process Accessibility trust has no preconditions.
    if unsafe { AXIsProcessTrusted() } != 0 {
        PermissionState::Granted
    } else {
        PermissionState::Missing
    }
}

fn prompt_accessibility() {
    // SAFETY: Standard CoreFoundation mutable dictionary with one static key/value pair.
    unsafe {
        let dict =
            CFDictionaryCreateMutable(std::ptr::null(), 1, std::ptr::null(), std::ptr::null());
        if !dict.is_null() {
            CFDictionarySetValue(dict, kAXTrustedCheckOptionPrompt, kCFBooleanTrue);
            let _ = AXIsProcessTrustedWithOptions(dict.cast());
            CFRelease(dict.cast());
        }
    }
}

fn screen_recording_status() -> PermissionState {
    // SAFETY: Non-prompting CoreGraphics preflight check.
    if unsafe { CGPreflightScreenCaptureAccess() } {
        PermissionState::Granted
    } else {
        PermissionState::Missing
    }
}

fn full_disk_access_status() -> PermissionState {
    let Some(home) = dirs::home_dir() else {
        return PermissionState::Unknown;
    };
    for rel in [
        "Library/Safari/Bookmarks.plist",
        "Library/Application Support/com.apple.TCC/TCC.db",
    ] {
        let path = home.join(rel);
        match std::fs::File::open(&path) {
            Ok(_) => return PermissionState::Granted,
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                return PermissionState::Missing;
            }
            Err(_) => {}
        }
    }
    PermissionState::Unknown
}

fn open_settings_url(url: &str) -> anyhow::Result<()> {
    let status = Command::new("/usr/bin/open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        anyhow::bail!("open returned status {status}");
    }
    Ok(())
}
