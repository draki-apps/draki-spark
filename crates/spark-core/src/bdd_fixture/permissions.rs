//! Cross-platform OS permission card templates for BDD fixtures.

use std::collections::BTreeMap;

use crate::permissions::{OsPermissionStatus, PermissionState};

const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
const AUTOMATION_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation";
const FULL_DISK_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
const SCREEN_CAPTURE_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

pub(super) fn parse_permission_state(raw: &str) -> PermissionState {
    match raw.trim().to_ascii_lowercase().as_str() {
        "granted" | "allow" | "allowed" | "true" => PermissionState::Granted,
        "missing" | "denied" | "false" => PermissionState::Missing,
        "not_applicable" | "na" => PermissionState::NotApplicable,
        _ => PermissionState::Unknown,
    }
}

pub(super) fn lookup_permission_state(
    map: &BTreeMap<String, String>,
    kind: &str,
) -> PermissionState {
    let needle = kind.trim();
    map.iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(needle))
        .map(|(_, value)| parse_permission_state(value))
        .unwrap_or(PermissionState::Unknown)
}

pub(super) fn build_permission_cards(map: &BTreeMap<String, String>) -> Vec<OsPermissionStatus> {
    let mut cards = vec![
        OsPermissionStatus {
            id: "accessibility".to_owned(),
            title_en: "Accessibility".to_owned(),
            title_zh: "辅助功能".to_owned(),
            description_en:
                "Required for window tiling, the window switcher, menu bar search, and text-field detection."
                    .to_owned(),
            description_zh: "窗口管理、窗口切换、菜单栏搜索与输入框感知必需。".to_owned(),
            features_en: "Window control · Focus context".to_owned(),
            features_zh: "窗口控制 · 输入框上下文".to_owned(),
            status: lookup_permission_state(map, "accessibility"),
            settings_url: ACCESSIBILITY_URL.to_owned(),
        },
        OsPermissionStatus {
            id: "automation".to_owned(),
            title_en: "Automation (Apple Events)".to_owned(),
            title_zh: "自动化（Apple Events）".to_owned(),
            description_en:
                "Lets Spark read active Finder selections, live browser tabs, and open terminals."
                    .to_owned(),
            description_zh: "允许读取访达选中文件、浏览器当前标签，以及在终端运行命令。".to_owned(),
            features_en: "Finder · Browser Tabs · Terminal".to_owned(),
            features_zh: "访达 · 浏览器标签 · 终端".to_owned(),
            status: lookup_permission_state(map, "automation"),
            settings_url: AUTOMATION_URL.to_owned(),
        },
        OsPermissionStatus {
            id: "full_disk_access".to_owned(),
            title_en: "Full Disk Access".to_owned(),
            title_zh: "完全磁盘访问权限".to_owned(),
            description_en: "Optional. Needed to index Safari bookmarks and history.".to_owned(),
            description_zh: "可选。用于读取 Safari 书签与历史记录。".to_owned(),
            features_en: "Safari Bookmarks · Safari History".to_owned(),
            features_zh: "Safari 书签 · Safari 历史记录".to_owned(),
            status: lookup_permission_state(map, "full_disk_access"),
            settings_url: FULL_DISK_URL.to_owned(),
        },
        OsPermissionStatus {
            id: "screen_recording".to_owned(),
            title_en: "Screen Recording".to_owned(),
            title_zh: "屏幕录制".to_owned(),
            description_en:
                "Optional. Only needed for interactive region OCR. Color picker uses NSColorSampler without it."
                    .to_owned(),
            description_zh: "可选。仅用于区域截图识字与扫码；屏幕拾色无需此权限。".to_owned(),
            features_en: "Screen OCR · QR Capture".to_owned(),
            features_zh: "截图识字 · 屏幕扫码".to_owned(),
            status: lookup_permission_state(map, "screen_recording"),
            settings_url: SCREEN_CAPTURE_URL.to_owned(),
        },
    ];
    for (key, value) in map {
        let id = key.trim().to_ascii_lowercase();
        if id.is_empty() || cards.iter().any(|card| card.id == id) {
            continue;
        }
        cards.push(OsPermissionStatus {
            id: id.clone(),
            title_en: id.clone(),
            title_zh: id.clone(),
            description_en: format!("Fixture permission `{id}`."),
            description_zh: format!("测试权限 `{id}`。"),
            features_en: "Fixture".to_owned(),
            features_zh: "测试".to_owned(),
            status: parse_permission_state(value),
            settings_url: String::new(),
        });
    }
    cards
}

pub(super) fn permission_request_label(map: &BTreeMap<String, String>, id: &str) -> Option<String> {
    match id {
        "accessibility" => Some("Opened Accessibility settings".to_owned()),
        "automation" => Some("Opened Automation settings".to_owned()),
        "full_disk_access" => Some("Opened Full Disk Access settings".to_owned()),
        "screen_recording" => Some("Opened Screen Recording settings".to_owned()),
        other => map
            .keys()
            .any(|key| key.trim().eq_ignore_ascii_case(other))
            .then(|| format!("Opened {other} settings")),
    }
}
