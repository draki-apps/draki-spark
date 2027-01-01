//! macOS TCC probes and System Settings deep links.
//!
//! Status checks never raise a modal dialog. Explicit requests may prompt, then open the pane.

use std::ffi::c_void;
use std::process::{Command, Stdio};

use super::{OsPermissionStatus, PermissionState};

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
        OsPermissionStatus {
            id: "accessibility".to_string(),
            title_en: "Accessibility".to_string(),
            title_zh: "辅助功能".to_string(),
            description_en: "Required for window tiling, the window switcher, menu bar search, and text-field detection.".to_string(),
            description_zh: "窗口管理、窗口切换、菜单栏搜索与输入框感知必需。".to_string(),
            features_en: "Window control · Focus context".to_string(),
            features_zh: "窗口控制 · 输入框上下文".to_string(),
            status: accessibility_status(),
            settings_url: ACCESSIBILITY_URL.to_string(),
        },
        OsPermissionStatus {
            id: "automation".to_string(),
            title_en: "Automation (Apple Events)".to_string(),
            title_zh: "自动化（Apple Events）".to_string(),
            description_en: "Lets Spark read active Finder selections, live browser tabs, and open terminals.".to_string(),
            description_zh: "允许读取访达选中文件、浏览器当前标签，以及在终端运行命令。".to_string(),
            features_en: "Finder · Browser Tabs · Terminal".to_string(),
            features_zh: "访达 · 浏览器标签 · 终端".to_string(),
            status: PermissionState::Unknown,
            settings_url: AUTOMATION_URL.to_string(),
        },
        OsPermissionStatus {
            id: "full_disk_access".to_string(),
            title_en: "Full Disk Access".to_string(),
            title_zh: "完全磁盘访问权限".to_string(),
            description_en: "Optional. Needed to index Safari bookmarks and history.".to_string(),
            description_zh: "可选。用于读取 Safari 书签与历史记录。".to_string(),
            features_en: "Safari Bookmarks · Safari History".to_string(),
            features_zh: "Safari 书签 · Safari 历史记录".to_string(),
            status: full_disk_access_status(),
            settings_url: FULL_DISK_URL.to_string(),
        },
        OsPermissionStatus {
            id: "screen_recording".to_string(),
            title_en: "Screen Recording".to_string(),
            title_zh: "屏幕录制".to_string(),
            description_en: "Optional. Only needed for interactive region OCR. Color picker uses NSColorSampler without it.".to_string(),
            description_zh: "可选。仅用于区域截图识字与扫码；屏幕拾色无需此权限。".to_string(),
            features_en: "Screen OCR · QR Capture".to_string(),
            features_zh: "截图识字 · 屏幕扫码".to_string(),
            status: screen_recording_status(),
            settings_url: SCREEN_CAPTURE_URL.to_string(),
        },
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
