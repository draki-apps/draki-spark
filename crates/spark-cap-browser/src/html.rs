//! Bounded read of the front tab's HTML. The script never contains a URL.

use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::catalog::resolve_browser;
use crate::parse::{FIELD_SEP, sanitize_single_line_title};
use crate::platform;

pub const MAX_EXTRACTED_HTML_BYTES: usize = 2 * 1024 * 1024;

/// Title plus HTML captured from the already-open front tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveTabPage {
    pub title: String,
    pub html: String,
}

/// Reads the front tab through AppleScript when the browser is enabled and already running.
///
/// Returns `None` on other platforms, for disabled or closed browsers, and when the page is empty.
pub fn read_active_tab_page_html(
    enabled: EnabledBrowsers,
    bundle_id: Option<&str>,
    app_name: Option<&str>,
) -> Option<ActiveTabPage> {
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && fixture.has_browser_data()
    {
        return crate::fixture::read_active_tab_html(&fixture, enabled, bundle_id, app_name);
    }
    let spec = resolve_browser(bundle_id, app_name)?;
    if !enabled.allows(spec.id) {
        return None;
    }
    platform::page_html(*spec)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn split_extraction(raw: &str) -> ActiveTabPage {
    match raw.split_once(FIELD_SEP) {
        Some((title, html)) => ActiveTabPage {
            title: sanitize_single_line_title(title),
            html: clamp_html_utf8(html, MAX_EXTRACTED_HTML_BYTES),
        },
        None => ActiveTabPage {
            title: String::new(),
            html: clamp_html_utf8(raw, MAX_EXTRACTED_HTML_BYTES),
        },
    }
}

pub(crate) fn clamp_html_utf8(raw: &str, max_bytes: usize) -> String {
    let end = raw.floor_char_boundary(max_bytes.min(raw.len()));
    let slice = &raw[..end];
    if slice.contains('\0') {
        slice.chars().filter(|&c| c != '\0').collect()
    } else {
        slice.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_title_and_html_on_the_field_separator_and_clamps_utf8() {
        let page = split_extraction("Rust\u{1f}<p>hi</p>");
        assert_eq!(page.title, "Rust");
        assert_eq!(page.html, "<p>hi</p>");
        let bare = split_extraction("<main>only</main>");
        assert!(bare.title.is_empty());
        assert_eq!(bare.html, "<main>only</main>");

        let cjk = clamp_html_utf8("<p>中文\0🚀内容</p>", 10);
        assert!(!cjk.contains('\0'));
        assert!(cjk.len() <= 10);
    }

    #[test]
    fn disabled_or_unknown_browsers_are_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = spark_plugin_sdk::browser_config::BrowserSourceStore::new(dir.path());
        store.set_enabled("chrome", false).unwrap();
        assert!(
            read_active_tab_page_html(store.snapshot(), Some("com.google.Chrome"), None).is_none()
        );
        assert!(
            read_active_tab_page_html(store.snapshot(), Some("com.apple.finder"), None).is_none()
        );
    }
}
