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
        aliases: &[
            "Google Chrome",
            "Chrome",
            "Chromium",
            "google-chrome",
            "chromium-browser",
            "org.chromium.Chromium",
            "com.google.Chrome.flatpak",
        ],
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
        aliases: &["Brave Browser", "Brave", "brave-browser"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "edge",
        name: "Edge",
        bundle_id: "com.microsoft.edgemac",
        app_name: "Microsoft Edge",
        aliases: &["Microsoft Edge", "Edge", "msedge", "microsoft-edge"],
        engine: BrowserEngine::Chromium,
    },
    BrowserSpec {
        id: "vivaldi",
        name: "Vivaldi",
        bundle_id: "com.vivaldi.Vivaldi",
        app_name: "Vivaldi",
        aliases: &["Vivaldi", "vivaldi"],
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
        && let Some(spec) = match_browser_token(bundle_id)
    {
        return Some(spec);
    }
    let app_name = cleaned(app_name)?;
    match_browser_token(app_name)
}

fn match_browser_token(raw: &str) -> Option<&'static BrowserSpec> {
    let trimmed = raw.trim().trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    if let Some(spec) = match_exact_spec(trimmed) {
        return Some(spec);
    }
    let base = trimmed.rsplit(['/', '\\']).next()?.trim();
    if base.is_empty() {
        return None;
    }
    if let Some(spec) = match_exact_spec(base) {
        return Some(spec);
    }
    let stem = [".app", ".exe", ".desktop"]
        .into_iter()
        .find_map(|ext| strip_ascii_suffix(base, ext))
        .unwrap_or(base);
    if let Some(spec) = match_exact_spec(stem) {
        return Some(spec);
    }
    let without_stable = strip_ascii_suffix(stem, "-stable").unwrap_or(stem);
    if let Some(spec) = match_exact_spec(without_stable) {
        return Some(spec);
    }
    let without_browser = strip_ascii_suffix(without_stable, "-browser")?;
    match_exact_spec(without_browser)
}

fn match_exact_spec(token: &str) -> Option<&'static BrowserSpec> {
    BROWSERS.iter().find(|spec| {
        spec.bundle_id.eq_ignore_ascii_case(token)
            || spec.app_name.eq_ignore_ascii_case(token)
            || spec.name.eq_ignore_ascii_case(token)
            || spec
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(token))
    })
}

fn strip_ascii_suffix<'a>(value: &'a str, suffix: &str) -> Option<&'a str> {
    let split = value.len().checked_sub(suffix.len())?;
    let tail = value.get(split..)?;
    let head = value.get(..split)?;
    tail.eq_ignore_ascii_case(suffix)
        .then_some(head)
        .filter(|stem| !stem.is_empty())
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
    fn resolves_windows_exe_paths_and_linux_desktop_and_wm_class_identifiers() {
        let cases = [
            (
                Some(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
                None,
                "edge",
            ),
            (
                Some(r"C:\Program Files (x86)\Microsoft\Edge\Application\MSEDGE.EXE"),
                Some("New Tab - Personal"),
                "edge",
            ),
            (
                Some(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
                Some("msedge"),
                "edge",
            ),
            (None, Some("msedge"), "edge"),
            (Some("msedge"), None, "edge"),
            (
                Some(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                None,
                "chrome",
            ),
            (
                Some(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
                None,
                "brave",
            ),
            (
                Some(r"C:\Program Files\Vivaldi\Application\vivaldi.exe"),
                None,
                "vivaldi",
            ),
            (
                Some(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
                None,
                "firefox",
            ),
            (
                Some("unrecognized-wm-class"),
                Some("firefox-esr"),
                "firefox",
            ),
            (Some("google-chrome"), None, "chrome"),
            (None, Some("Google-chrome"), "chrome"),
            (Some("/usr/bin/google-chrome-stable"), None, "chrome"),
            (Some("chromium-browser"), None, "chrome"),
            (Some("chromium-browser.desktop"), None, "chrome"),
            (Some("brave-browser"), None, "brave"),
            (None, Some("brave-browser-stable.desktop"), "brave"),
            (Some("microsoft-edge"), None, "edge"),
            (Some("microsoft-edge-stable"), None, "edge"),
            (Some("vivaldi-stable"), None, "vivaldi"),
            (None, Some("vivaldi"), "vivaldi"),
            (Some("org.mozilla.firefox.desktop"), None, "firefox"),
        ];
        for (bundle, app, expected_id) in cases {
            let resolved = resolve_browser(bundle, app)
                .unwrap_or_else(|| panic!("expected match for ({bundle:?}, {app:?})"));
            assert_eq!(resolved.id, expected_id, "({bundle:?}, {app:?})");
        }

        for rejected in [
            r"C:\Windows\explorer.exe",
            "org.gnome.Nautilus.desktop",
            "file-browser",
            "文件浏览器",
            r"\\\",
            "///",
            ".exe",
            "-stable",
            "-browser",
        ] {
            assert!(
                resolve_browser(Some(rejected), Some(rejected)).is_none(),
                "must reject non-browser {rejected}"
            );
        }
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
