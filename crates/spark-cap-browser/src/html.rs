//! Bounded read of the front tab's HTML. The script never contains a URL.

use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::catalog::resolve_browser;
use crate::platform;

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
    use crate::parse::FIELD_SEP;
    match raw.split_once(FIELD_SEP) {
        Some((title, html)) => ActiveTabPage {
            title: title.trim().to_owned(),
            html: html.to_owned(),
        },
        None => ActiveTabPage {
            title: String::new(),
            html: raw.to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_title_and_html_on_the_field_separator() {
        let page = split_extraction("Rust\u{1f}<p>hi</p>");
        assert_eq!(page.title, "Rust");
        assert_eq!(page.html, "<p>hi</p>");
        let bare = split_extraction("<main>only</main>");
        assert!(bare.title.is_empty());
        assert_eq!(bare.html, "<main>only</main>");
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
