//! Cross-platform OS permission card templates for BDD fixtures.

use std::collections::BTreeMap;

use crate::i18n::{DEFAULT_LOCALE, FormatValue, ZH_CN_LOCALE, format_for, t_for};
use crate::permissions::{OsPermissionStatus, PermissionState, localized_permission_card};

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
        localized_permission_card(
            "accessibility",
            "accessibility",
            lookup_permission_state(map, "accessibility"),
            ACCESSIBILITY_URL,
        ),
        localized_permission_card(
            "automation",
            "automation",
            lookup_permission_state(map, "automation"),
            AUTOMATION_URL,
        ),
        localized_permission_card(
            "full_disk_access",
            "fullDiskAccess",
            lookup_permission_state(map, "full_disk_access"),
            FULL_DISK_URL,
        ),
        localized_permission_card(
            "screen_recording",
            "screenRecording",
            lookup_permission_state(map, "screen_recording"),
            SCREEN_CAPTURE_URL,
        ),
    ];
    for (key, value) in map {
        let id = key.trim().to_ascii_lowercase();
        if id.is_empty() || cards.iter().any(|card| card.id == id) {
            continue;
        }
        let args = [("id", FormatValue::from(id.as_str()))];
        cards.push(OsPermissionStatus {
            id: id.clone(),
            title_en: id.clone(),
            title_zh: id,
            description_en: format_for(DEFAULT_LOCALE, "permissions.fixtureDescription", &args),
            description_zh: format_for(ZH_CN_LOCALE, "permissions.fixtureDescription", &args),
            features_en: t_for(DEFAULT_LOCALE, "permissions.fixtureFeatures"),
            features_zh: t_for(ZH_CN_LOCALE, "permissions.fixtureFeatures"),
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
