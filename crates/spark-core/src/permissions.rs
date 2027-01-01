//! OS permission status inspection and one-click system settings deep links.
//!
//! macOS probes (`AXIsProcessTrusted`, `CGPreflightScreenCaptureAccess`, and non-prompting
//! Full Disk Access checks) never trigger modal system dialogs while refreshing status.
//! Explicit user actions request authorization or open the exact System Settings pane.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsPermissionStatus {
    Granted,
    Denied,
    Unknown,
    NotApplicable,
}

impl OsPermissionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Denied => "denied",
            Self::Unknown => "unknown",
            Self::NotApplicable => "not_applicable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsPermissionCard {
    pub id: String,
    pub title_en: String,
    pub title_zh: String,
    pub description_en: String,
    pub description_zh: String,
    pub features_en: String,
    pub features_zh: String,
    pub status: OsPermissionStatus,
    pub settings_url: String,
}

/// Returns live OS permission status cards for the Settings → Permissions panel.
pub fn list_os_permissions() -> Vec<OsPermissionCard> {
    #[cfg(target_os = "macos")]
    {
        macos::list_permissions()
    }
    #[cfg(not(target_os = "macos"))]
    {
        non_macos_permissions()
    }
}

/// Triggers the OS permission prompt (where supported) and opens the matching Settings pane.
pub fn request_os_permission(permission_id: &str) -> anyhow::Result<String> {
    let id = permission_id.trim().to_ascii_lowercase();
    #[cfg(target_os = "macos")]
    {
        macos::request_permission(&id)
    }
    #[cfg(not(target_os = "macos"))]
    {
        anyhow::bail!(
            "OS permission `{id}` does not require macOS privacy approval on this platform"
        )
    }
}

#[cfg(not(target_os = "macos"))]
fn non_macos_permissions() -> Vec<OsPermissionCard> {
    vec![OsPermissionCard {
        id: "desktop-integration".to_string(),
        title_en: "Desktop Permissions".to_string(),
        title_zh: "桌面系统权限".to_string(),
        description_en: "macOS TCC privacy prompts are not required on this platform.".to_string(),
        description_zh: "当前操作系统不需要 macOS TCC 隐私授权。".to_string(),
        features_en: "Files · Clipboard · Plugins".to_string(),
        features_zh: "文件 · 剪贴板 · 插件".to_string(),
        status: OsPermissionStatus::NotApplicable,
        settings_url: String::new(),
    }]
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::process::{Command, Stdio};

    use super::{OsPermissionCard, OsPermissionStatus};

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

    pub(super) fn list_permissions() -> Vec<OsPermissionCard> {
        vec![
            OsPermissionCard {
                id: "accessibility".to_string(),
                title_en: "Accessibility".to_string(),
                title_zh: "辅助功能".to_string(),
                description_en:
                    "Required for window tiling (`wm`), window switcher (`win`), menu bar search (`menu`), and text-field detection."
                        .to_string(),
                description_zh:
                    "窗口管理（wm）、窗口切换（win）、菜单栏搜索（menu）与输入框感知必需。"
                        .to_string(),
                features_en: "wm · win · menu · Focus Context".to_string(),
                features_zh: "wm · win · menu · 输入框上下文".to_string(),
                status: accessibility_status(),
                settings_url: ACCESSIBILITY_URL.to_string(),
            },
            OsPermissionCard {
                id: "automation".to_string(),
                title_en: "Automation (Apple Events)".to_string(),
                title_zh: "自动化（Apple Events）".to_string(),
                description_en:
                    "Lets Spark read active Finder selections, live browser tabs (`tab`, `qr`, `bw`, `otp`), and open terminals."
                        .to_string(),
                description_zh:
                    "允许读取访达选中文件、浏览器当前标签（tab / qr / bw / otp）及在终端运行命令。"
                        .to_string(),
                features_en: "Finder · Browser Tabs · Terminal".to_string(),
                features_zh: "访达 · 浏览器标签 · 终端".to_string(),
                status: OsPermissionStatus::Unknown,
                settings_url: AUTOMATION_URL.to_string(),
            },
            OsPermissionCard {
                id: "full_disk_access".to_string(),
                title_en: "Full Disk Access".to_string(),
                title_zh: "完全磁盘访问权限".to_string(),
                description_en:
                    "Optional. Needed to index Safari bookmarks and history (`bm`, `hist`)."
                        .to_string(),
                description_zh:
                    "可选。用于读取 Safari 书签与历史记录（bm / hist）。".to_string(),
                features_en: "Safari Bookmarks · Safari History".to_string(),
                features_zh: "Safari 书签 · Safari 历史记录".to_string(),
                status: full_disk_access_status(),
                settings_url: FULL_DISK_URL.to_string(),
            },
            OsPermissionCard {
                id: "screen_recording".to_string(),
                title_en: "Screen Recording".to_string(),
                title_zh: "屏幕录制".to_string(),
                description_en:
                    "Optional. Only needed for interactive region OCR (`ocr`). Color picker uses NSColorSampler without it."
                        .to_string(),
                description_zh:
                    "可选。仅用于区域截图识字与扫码（ocr）；屏幕拾色无需此权限。".to_string(),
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

    fn accessibility_status() -> OsPermissionStatus {
        // SAFETY: Querying current process Accessibility trust has no preconditions.
        if unsafe { AXIsProcessTrusted() } != 0 {
            OsPermissionStatus::Granted
        } else {
            OsPermissionStatus::Denied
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

    fn screen_recording_status() -> OsPermissionStatus {
        // SAFETY: Non-prompting CoreGraphics preflight check.
        if unsafe { CGPreflightScreenCaptureAccess() } {
            OsPermissionStatus::Granted
        } else {
            OsPermissionStatus::Denied
        }
    }

    fn full_disk_access_status() -> OsPermissionStatus {
        let Some(home) = dirs::home_dir() else {
            return OsPermissionStatus::Unknown;
        };
        for rel in [
            "Library/Safari/Bookmarks.plist",
            "Library/Application Support/com.apple.TCC/TCC.db",
        ] {
            let path = home.join(rel);
            match std::fs::File::open(&path) {
                Ok(_) => return OsPermissionStatus::Granted,
                Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                    return OsPermissionStatus::Denied;
                }
                Err(_) => {}
            }
        }
        OsPermissionStatus::Unknown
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_permission_cards_with_bilingual_metadata() {
        let cards = list_os_permissions();
        assert!(!cards.is_empty());
        for card in &cards {
            assert!(!card.id.is_empty());
            assert!(!card.title_en.is_empty());
            assert!(!card.title_zh.is_empty());
            assert!(!card.description_en.is_empty());
            assert!(!card.description_zh.is_empty());
        }
        #[cfg(target_os = "macos")]
        {
            let ids: Vec<_> = cards.iter().map(|c| c.id.as_str()).collect();
            assert_eq!(
                ids,
                [
                    "accessibility",
                    "automation",
                    "full_disk_access",
                    "screen_recording"
                ]
            );
        }
    }

    #[test]
    fn unknown_permission_returns_error() {
        assert!(request_os_permission("does-not-exist").is_err());
    }
}
