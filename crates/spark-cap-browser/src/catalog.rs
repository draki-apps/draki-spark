//! Known browsers and the shared tab records.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BrowserEngine {
    Chromium,
    Safari,
    Firefox,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BrowserSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub bundle_id: &'static str,
    pub app_name: &'static str,
    pub aliases: &'static [&'static str],
    pub engine: BrowserEngine,
}

pub(crate) const BROWSERS: &[BrowserSpec] = &[
    BrowserSpec {
        id: "chrome",
        name: "Chrome",
        bundle_id: "com.google.Chrome",
        app_name: "Google Chrome",
        aliases: &["Google Chrome", "Chrome", "Chromium"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "arc",
        name: "Arc",
        bundle_id: "company.thebrowser.Browser",
        app_name: "Arc",
        aliases: &["Arc"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "brave",
        name: "Brave",
        bundle_id: "com.brave.Browser",
        app_name: "Brave Browser",
        aliases: &["Brave Browser", "Brave"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "edge",
        name: "Edge",
        bundle_id: "com.microsoft.edgemac",
        app_name: "Microsoft Edge",
        aliases: &["Microsoft Edge", "Edge"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "vivaldi",
        name: "Vivaldi",
        bundle_id: "com.vivaldi.Vivaldi",
        app_name: "Vivaldi",
        aliases: &["Vivaldi"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "safari",
        name: "Safari",
        bundle_id: "com.apple.Safari",
        app_name: "Safari",
        aliases: &["Safari"],
        engine: BrowserEngine::Safari,
    },
    BrowserSpec {
        id: "firefox",
        name: "Firefox",
        bundle_id: "org.mozilla.firefox",
        app_name: "Firefox",
        aliases: &["Firefox", "Mozilla Firefox", "firefox-esr"],
        engine: BrowserEngine::Firefox,
    },
];

/// One open browser tab. Indexes are 1-based, matching AppleScript windows and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserTab {
    pub browser_id: String,
    pub browser_name: String,
    pub bundle_id: String,
    pub window_index: u32,
    pub tab_index: u32,
    pub title: String,
    pub url: String,
    pub is_active: bool,
}

/// The single frontmost webpage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveBrowserTab {
    pub browser_id: String,
    pub browser_name: String,
    pub bundle_id: String,
    pub title: String,
    pub url: String,
}

pub(crate) fn spec_by_id(id: &str) -> Option<&'static BrowserSpec> {
    BROWSERS
        .iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(id.trim()))
}

pub(crate) fn resolve_browser(
    bundle_id: Option<&str>,
    app_name: Option<&str>,
) -> Option<&'static BrowserSpec> {
    if let Some(bundle_id) = cleaned(bundle_id)
        && let Some(spec) = BROWSERS
            .iter()
            .find(|spec| spec.bundle_id.eq_ignore_ascii_case(bundle_id))
    {
        return Some(spec);
    }
    let app_name = cleaned(app_name)?;
    let app_name = app_name.strip_suffix(".app").unwrap_or(app_name);
    BROWSERS.iter().find(|spec| {
        spec.app_name.eq_ignore_ascii_case(app_name)
            || spec.name.eq_ignore_ascii_case(app_name)
            || spec
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(app_name))
    })
}

fn cleaned(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// Static AppleScript application name. Callers cannot substitute another string.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn allowed_app_name(spec: &BrowserSpec) -> Option<&'static str> {
    match spec.id {
        "chrome" => Some("Google Chrome"),
        "arc" => Some("Arc"),
        "brave" => Some("Brave Browser"),
        "edge" => Some("Microsoft Edge"),
        "vivaldi" => Some("Vivaldi"),
        "safari" => Some("Safari"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_frontmost_browsers_and_rejects_finder() {
        for bundle in [
            "com.google.Chrome",
            "company.thebrowser.Browser",
            "com.apple.Safari",
            "com.brave.Browser",
            "com.microsoft.edgemac",
            "com.vivaldi.Vivaldi",
            "org.mozilla.firefox",
            "COM.GOOGLE.CHROME",
        ] {
            assert!(
                resolve_browser(Some(bundle), None).is_some(),
                "bundle should match: {bundle}"
            );
        }
        assert!(resolve_browser(Some("com.apple.finder"), None).is_none());
        assert!(resolve_browser(Some("com.apple.finder"), Some("Finder")).is_none());
        assert!(resolve_browser(None, Some("Finder")).is_none());
        assert!(resolve_browser(None, Some("Google Chrome Helper")).is_none());
        assert!(resolve_browser(Some("com.google.Chrome.helper"), None).is_none());
        assert!(resolve_browser(None, None).is_none());
        assert!(resolve_browser(None, Some("Google Chrome")).is_some());
        assert!(resolve_browser(None, Some("Chromium")).is_some());
        assert!(resolve_browser(None, Some("Firefox")).is_some());
        assert!(resolve_browser(None, Some("Mozilla Firefox")).is_some());
        assert!(resolve_browser(None, Some("google chrome.app")).is_some());
        assert!(resolve_browser(None, Some("Brave Browser")).is_some());
        assert!(resolve_browser(None, Some("Microsoft Edge")).is_some());
        assert!(resolve_browser(None, Some("Safari")).is_some());
        assert!(resolve_browser(Some("com.apple.Safari"), Some("Finder")).is_some());
        assert_eq!(
            resolve_browser(Some("  com.microsoft.edgemac  "), None)
                .unwrap()
                .id,
            "edge"
        );
    }

    #[test]
    fn allowlist_ignores_tampered_app_names() {
        let mut chrome = BROWSERS[0];
        chrome.app_name = "Google Chrome\"; do shell script \"id";
        assert_eq!(allowed_app_name(&chrome), Some("Google Chrome"));
        chrome.id = "chrome-evil";
        assert!(allowed_app_name(&chrome).is_none());
        assert!(allowed_app_name(spec_by_id("firefox").unwrap()).is_none());
    }
}
