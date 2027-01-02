//! Public tab queries. Invalid targets return before any process is spawned.

use serde::{Deserialize, Serialize};
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::catalog::{ActiveBrowserTab, BROWSERS, BrowserTab, resolve_browser};
use crate::platform;
use crate::sort::sort_open_tabs;

/// JSON focus target. Window and tab indexes are 1-based.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusTarget {
    pub bundle_id: String,
    pub window_index: u32,
    pub tab_index: u32,
}

/// Whether this frontmost app is one of the browsers we know how to read.
pub fn is_supported_browser(bundle_id: Option<&str>, app_name: Option<&str>) -> bool {
    resolve_browser(bundle_id, app_name).is_some()
}

/// Fast single-shot read of the active tab when Spark is summoned over a browser.
///
/// Returns `None` for unsupported apps, blank pages, and browsers that are not already running.
pub fn probe_active_tab_for_app(
    bundle_id: Option<&str>,
    app_name: Option<&str>,
) -> Option<ActiveBrowserTab> {
    let spec = resolve_browser(bundle_id, app_name)?;
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && fixture.has_browser_data()
    {
        return crate::fixture::probe_active_tab(&fixture, spec);
    }
    platform::active_tab(*spec)
}

/// Open tabs for every enabled browser that is already running.
pub fn list_open_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && let Some(tabs) = crate::fixture::list_open_tabs(&fixture, enabled)
    {
        return tabs;
    }
    #[cfg(target_os = "macos")]
    let mut tabs = {
        let specs = browsers_to_query(enabled);
        match specs.as_slice() {
            [] => Vec::new(),
            [only] => platform::list_tabs(**only),
            many => std::thread::scope(|scope| {
                let handles: Vec<_> = many
                    .iter()
                    .map(|spec| {
                        let s = **spec;
                        scope.spawn(move || platform::list_tabs(s))
                    })
                    .collect();
                let mut collected = Vec::new();
                for handle in handles {
                    if let Ok(found) = handle.join() {
                        collected.extend(found);
                    }
                }
                collected
            }),
        }
    };
    #[cfg(not(target_os = "macos"))]
    let mut tabs = platform::list_open_tabs(enabled);
    sort_open_tabs(&mut tabs, None);
    if tabs.len() > crate::parse::MAX_TOTAL_OPEN_TABS {
        tabs.truncate(crate::parse::MAX_TOTAL_OPEN_TABS);
    }
    tabs
}

/// Activates an existing tab. Disabled browsers and bogus indexes never spawn AppleScript.
pub fn focus_browser_tab(
    enabled: EnabledBrowsers,
    bundle_id: &str,
    window_index: u32,
    tab_index: u32,
) -> anyhow::Result<()> {
    if window_index == 0 || tab_index == 0 {
        anyhow::bail!("invalid tab target");
    }
    let Some(spec) = resolve_browser(Some(bundle_id), None) else {
        anyhow::bail!("invalid tab target");
    };
    if !enabled.allows(spec.id) {
        anyhow::bail!("browser source disabled");
    }
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && fixture.has_browser_tabs()
    {
        return crate::fixture::focus_tab(&fixture, spec, window_index, tab_index);
    }
    platform::focus(*spec, window_index, tab_index)
}

/// Validates a focus payload and canonicalizes the bundle id. Does not touch the browser.
pub fn parse_focus_target(payload: &str) -> Option<FocusTarget> {
    let parsed: FocusTarget = serde_json::from_str(payload).ok()?;
    if parsed.window_index == 0 || parsed.tab_index == 0 {
        return None;
    }
    let spec = resolve_browser(Some(&parsed.bundle_id), None)?;
    Some(FocusTarget {
        bundle_id: spec.bundle_id.to_owned(),
        window_index: parsed.window_index,
        tab_index: parsed.tab_index,
    })
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn browsers_to_query(
    enabled: EnabledBrowsers,
) -> Vec<&'static crate::catalog::BrowserSpec> {
    BROWSERS
        .iter()
        .filter(|spec| enabled.allows(spec.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use spark_plugin_sdk::browser_config::BrowserSourceStore;

    use super::*;

    fn store_with(enabled_ids: &[&str]) -> (tempfile::TempDir, EnabledBrowsers) {
        let dir = tempfile::tempdir().unwrap();
        let store = BrowserSourceStore::new(dir.path());
        for id in [
            "chrome", "arc", "brave", "edge", "vivaldi", "safari", "firefox",
        ] {
            store.set_enabled(id, enabled_ids.contains(&id)).unwrap();
        }
        let enabled = store.snapshot();
        (dir, enabled)
    }

    #[test]
    fn supported_browser_matching_rejects_finder() {
        assert!(is_supported_browser(Some("com.google.Chrome"), None));
        assert!(is_supported_browser(None, Some("google chrome.app")));
        assert!(!is_supported_browser(
            Some("com.apple.finder"),
            Some("Finder")
        ));
        assert!(!is_supported_browser(None, None));
        assert!(probe_active_tab_for_app(Some("com.apple.finder"), Some("Finder")).is_none());
        assert!(probe_active_tab_for_app(None, None).is_none());
    }

    #[test]
    fn enabled_browsers_filter_the_query_set() {
        let (_dir, enabled) = store_with(&["chrome", "brave"]);
        let ids: Vec<_> = browsers_to_query(enabled)
            .into_iter()
            .map(|spec| spec.id)
            .collect();
        assert_eq!(ids, vec!["chrome", "brave"]);
        let (_dir, none) = store_with(&[]);
        assert!(list_open_tabs(none).is_empty());
    }

    #[test]
    fn focus_payload_round_trips_and_rejects_invalid_targets() {
        let payload = serde_json::to_string(&FocusTarget {
            bundle_id: "com.vivaldi.Vivaldi".to_owned(),
            window_index: 2,
            tab_index: 4,
        })
        .unwrap();
        let decoded = parse_focus_target(&payload).unwrap();
        assert_eq!(decoded.bundle_id, "com.vivaldi.Vivaldi");
        assert_eq!(decoded.window_index, 2);
        assert_eq!(decoded.tab_index, 4);
        let canonical = parse_focus_target(
            r#"{"bundle_id":" COM.MICROSOFT.EDGEMAC ","window_index":3,"tab_index":1}"#,
        )
        .unwrap();
        assert_eq!(canonical.bundle_id, "com.microsoft.edgemac");

        for invalid in [
            "",
            "{}",
            "[]",
            "not-json",
            r#"{"bundle_id":"com.apple.finder","window_index":1,"tab_index":1}"#,
            r#"{"bundle_id":"com.apple.Safari","window_index":0,"tab_index":1}"#,
            r#"{"bundle_id":"com.apple.Safari","window_index":1,"tab_index":0}"#,
            r#"{"bundle_id":"","window_index":1,"tab_index":1}"#,
            r#"{"bundle_id":"com.apple.Safari","window_index":"1","tab_index":1}"#,
            r#"{"bundle_id":"com.apple.Safari","window_index":-1,"tab_index":1}"#,
            r#"{"window_index":1,"tab_index":1}"#,
        ] {
            assert!(
                parse_focus_target(invalid).is_none(),
                "expected invalid payload: {invalid}"
            );
        }
    }

    #[test]
    fn focus_rejects_invalid_targets_without_spawning() {
        let (_dir, enabled) = store_with(&["chrome", "safari", "arc", "brave", "edge", "vivaldi"]);
        let invalid = focus_browser_tab(enabled, "com.apple.finder", 1, 1).unwrap_err();
        assert!(invalid.to_string().contains("invalid"));
        let zero = focus_browser_tab(enabled, "com.apple.Safari", 0, 2).unwrap_err();
        assert!(zero.to_string().contains("invalid"));
        let (_dir, disabled) = store_with(&["chrome"]);
        let blocked = focus_browser_tab(disabled, "com.apple.Safari", 1, 2).unwrap_err();
        assert!(blocked.to_string().contains("disabled"));
    }
}
