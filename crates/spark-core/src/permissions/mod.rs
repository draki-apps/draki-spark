//! OS permission status inspection and one-click system settings deep links.
//!
//! macOS probes (`AXIsProcessTrusted`, `CGPreflightScreenCaptureAccess`, and non-prompting
//! Full Disk Access checks) never trigger modal system dialogs while refreshing status.
//! Explicit user actions request authorization or open the exact System Settings pane.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::i18n::{DEFAULT_LOCALE, FormatValue, ZH_CN_LOCALE, format_for, t_for};
use crate::model::{ItemAction, ItemKind, SearchItem};

mod cache;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(test)]
mod tests;

/// Grant state for a Settings card and for search-box pre-flight.
///
/// [`PermissionState::Missing`] serializes as `denied` so existing Settings clients keep working.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    Granted,
    #[serde(rename = "denied")]
    Missing,
    Unknown,
    NotApplicable,
}

impl PermissionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Granted => "granted",
            Self::Missing => "denied",
            Self::Unknown => "unknown",
            Self::NotApplicable => "not_applicable",
        }
    }
}

/// One OS permission row, including the features that currently need it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsPermissionStatus {
    pub id: String,
    pub title_en: String,
    pub title_zh: String,
    pub description_en: String,
    pub description_zh: String,
    pub features_en: String,
    pub features_zh: String,
    pub status: PermissionState,
    pub settings_url: String,
}

/// Historical name for [`OsPermissionStatus`].
pub type OsPermissionCard = OsPermissionStatus;

pub(crate) fn localized_permission_card(
    id: &str,
    i18n_prefix: &str,
    status: PermissionState,
    settings_url: &str,
) -> OsPermissionStatus {
    let title_key = format!("permissions.{i18n_prefix}Title");
    let desc_key = format!("permissions.{i18n_prefix}Description");
    let feat_key = format!("permissions.{i18n_prefix}Features");
    OsPermissionStatus {
        id: id.to_string(),
        title_en: t_for(DEFAULT_LOCALE, &title_key),
        title_zh: t_for(ZH_CN_LOCALE, &title_key),
        description_en: t_for(DEFAULT_LOCALE, &desc_key),
        description_zh: t_for(ZH_CN_LOCALE, &desc_key),
        features_en: t_for(DEFAULT_LOCALE, &feat_key),
        features_zh: t_for(ZH_CN_LOCALE, &feat_key),
        status,
        settings_url: settings_url.to_string(),
    }
}

/// Drops the cached probe so the next read hits the operating system.
pub fn invalidate_os_permission_cache() {
    cache::global_cache().invalidate();
}

/// Returns live OS permission status cards for the Settings → Permissions panel.
pub fn list_os_permissions() -> Vec<OsPermissionStatus> {
    probe_os_permissions_with_consumers(&HashMap::new())
}

/// Same cards as [`list_os_permissions`], with feature labels taken from `consumers`.
///
/// A permission id absent from `consumers` keeps its built-in feature text. Present keys
/// replace that text with the consumer names joined by ` · `.
pub fn probe_os_permissions_with_consumers(
    consumers: &HashMap<String, Vec<String>>,
) -> Vec<OsPermissionStatus> {
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(mut cards) = fixture.permission_cards()
    {
        overlay_permission_consumers(&mut cards, consumers);
        return cards;
    }
    let mut cards = cache::global_cache().get_or_load(load_permission_cards);
    overlay_permission_consumers(&mut cards, consumers);
    cards
}

/// Required permissions whose cached status is [`PermissionState::Missing`].
///
/// Non-macOS platforms always return an empty list so Linux and Windows plugins are never
/// blocked on macOS TCC permissions.
pub fn missing_required_os_permissions(required: &[String]) -> Vec<OsPermissionStatus> {
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(statuses) = fixture.permission_cards()
    {
        return missing_from_statuses(required, &statuses);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = required;
        Vec::new()
    }
    #[cfg(target_os = "macos")]
    {
        let statuses = probe_os_permissions_with_consumers(&HashMap::new());
        missing_from_statuses(required, &statuses)
    }
}

/// Pure filter used by search pre-flight and unit tests on every platform.
pub fn missing_from_statuses(
    required: &[String],
    statuses: &[OsPermissionStatus],
) -> Vec<OsPermissionStatus> {
    required
        .iter()
        .filter_map(|id| {
            let needle = id.trim();
            if needle.is_empty() {
                return None;
            }
            statuses
                .iter()
                .find(|status| status.id.eq_ignore_ascii_case(needle))
                .filter(|status| status.status == PermissionState::Missing)
                .cloned()
        })
        .collect()
}

/// Top-pinned guidance row that asks the host to open System Settings for `perm`.
pub fn permission_guidance_item(
    plugin_id: &str,
    plugin_name: &str,
    perm: &OsPermissionStatus,
    zh: bool,
) -> SearchItem {
    let (title, subtitle, badge) = guidance_copy(perm, plugin_name, zh);
    SearchItem {
        id: format!("permission-guide:{plugin_id}:{}", perm.id),
        title,
        subtitle,
        kind: ItemKind::SystemCommand,
        icon_key: if perm.id.eq_ignore_ascii_case("accessibility") {
            "shield".to_string()
        } else {
            "lock".to_string()
        },
        path: None,
        preview_text: None,
        badge: Some(badge),
        autocomplete: None,
        score: 95_000,
        primary_action: ItemAction::RequestOsPermission {
            permission_id: perm.id.clone(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

/// Triggers the OS permission prompt (where supported) and opens the matching Settings pane.
pub fn request_os_permission(permission_id: &str) -> anyhow::Result<String> {
    let id = permission_id.trim().to_ascii_lowercase();
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(result) = fixture.request_permission(&id)
    {
        return result;
    }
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

pub(crate) fn overlay_permission_consumers(
    cards: &mut [OsPermissionStatus],
    consumers: &HashMap<String, Vec<String>>,
) {
    for card in cards {
        let Some(names) = consumer_names(consumers, &card.id) else {
            continue;
        };
        let joined = names.join(" · ");
        card.features_en.clone_from(&joined);
        card.features_zh = joined;
    }
}

fn consumer_names<'a>(
    consumers: &'a HashMap<String, Vec<String>>,
    id: &str,
) -> Option<Vec<&'a str>> {
    let (_, names) = consumers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(id))?;
    let labels: Vec<&str> = names
        .iter()
        .map(|name| name.trim())
        .filter(|name| !name.is_empty())
        .collect();
    if labels.is_empty() {
        None
    } else {
        Some(labels)
    }
}

fn guidance_copy(
    perm: &OsPermissionStatus,
    plugin_name: &str,
    zh: bool,
) -> (String, String, String) {
    let (locale, perm_title, perm_desc) = if zh {
        (
            ZH_CN_LOCALE,
            perm.title_zh.as_str(),
            perm.description_zh
                .trim()
                .trim_end_matches(['.', '\u{3002}']),
        )
    } else {
        (
            DEFAULT_LOCALE,
            perm.title_en.as_str(),
            perm.description_en.trim().trim_end_matches('.'),
        )
    };
    let title = format_for(
        locale,
        "permissions.guidanceTitle",
        &[
            ("permission", FormatValue::from(perm_title)),
            ("plugin", FormatValue::from(plugin_name)),
        ],
    );
    let subtitle = format_for(
        locale,
        "permissions.guidanceSubtitle",
        &[("description", FormatValue::from(perm_desc))],
    );
    let badge = t_for(locale, "permissions.guidanceBadge");
    (title, subtitle, badge)
}

fn load_permission_cards() -> Vec<OsPermissionStatus> {
    #[cfg(target_os = "macos")]
    {
        macos::list_permissions()
    }
    #[cfg(not(target_os = "macos"))]
    {
        non_macos_permissions()
    }
}

#[cfg(not(target_os = "macos"))]
fn non_macos_permissions() -> Vec<OsPermissionStatus> {
    vec![localized_permission_card(
        "desktop-integration",
        "desktopIntegration",
        PermissionState::NotApplicable,
        "",
    )]
}
