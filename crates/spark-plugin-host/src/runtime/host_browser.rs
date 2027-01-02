use spark_cap_browser::{
    BrowserSourceStore, focus_browser_tab, list_open_tabs, read_active_tab_page_html,
};
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use super::StoreState;
use super::draki::spark_plugin::types::BrowserTab as WitTab;
use super::setup::lock;

impl StoreState {
    pub(super) fn list_browser_tabs(&self) -> Result<Vec<WitTab>, String> {
        self.require_cap("browser:read")?;
        let enabled = self.enabled_browsers();
        Ok(list_open_tabs(enabled)
            .into_iter()
            .map(|tab| WitTab {
                browser: tab.bundle_id,
                window_index: tab.window_index,
                tab_index: tab.tab_index,
                title: tab.title,
                url: tab.url,
                active: tab.is_active,
            })
            .collect())
    }

    pub(super) fn active_page_html(&self) -> Result<Option<String>, String> {
        self.require_cap("browser:read")?;
        let tab = lock(&self.host.active_browser_tab).clone();
        let enabled = self.enabled_browsers();
        let page = read_active_tab_page_html(
            enabled,
            tab.as_ref().map(|tab| tab.bundle_id.as_str()),
            tab.as_ref().map(|tab| tab.browser_name.as_str()),
        );
        Ok(page.map(|page| page.html).filter(|html| !html.is_empty()))
    }

    pub(super) fn enabled_browser_sources(&self) -> Result<String, String> {
        self.require_cap("browser:read")?;
        Ok(sources_json(self.enabled_browsers()))
    }

    pub(super) fn focus_browser_tab(
        &self,
        browser: &str,
        window_index: u32,
        tab_index: u32,
    ) -> Result<(), String> {
        self.require_cap("browser:control")?;
        let enabled = self.enabled_browsers();
        focus_browser_tab(
            enabled,
            &bundle_for_browser(browser),
            window_index,
            tab_index,
        )
        .map_err(|err| err.to_string())
    }

    fn enabled_browsers(&self) -> EnabledBrowsers {
        let config = lock(&self.host.config_dir).clone();
        BrowserSourceStore::new(&config).snapshot()
    }
}

fn sources_json(enabled: EnabledBrowsers) -> String {
    let mut map = serde_json::Map::new();
    for id in [
        "chrome", "arc", "brave", "edge", "vivaldi", "safari", "firefox",
    ] {
        map.insert(id.to_string(), serde_json::Value::Bool(enabled.allows(id)));
    }
    serde_json::Value::Object(map).to_string()
}

fn bundle_for_browser(name: &str) -> String {
    let key = name.trim().to_ascii_lowercase();
    const TABLE: &[(&str, &str)] = &[
        ("chrome", "com.google.Chrome"),
        ("google chrome", "com.google.Chrome"),
        ("com.google.chrome", "com.google.Chrome"),
        ("arc", "company.thebrowser.Browser"),
        ("company.thebrowser.browser", "company.thebrowser.Browser"),
        ("brave", "com.brave.Browser"),
        ("brave browser", "com.brave.Browser"),
        ("com.brave.browser", "com.brave.Browser"),
        ("edge", "com.microsoft.edgemac"),
        ("microsoft edge", "com.microsoft.edgemac"),
        ("com.microsoft.edgemac", "com.microsoft.edgemac"),
        ("vivaldi", "com.vivaldi.Vivaldi"),
        ("com.vivaldi.vivaldi", "com.vivaldi.Vivaldi"),
        ("safari", "com.apple.Safari"),
        ("com.apple.safari", "com.apple.Safari"),
    ];
    TABLE
        .iter()
        .find(|(alias, _)| *alias == key)
        .map(|(_, bundle)| (*bundle).to_string())
        .unwrap_or_else(|| name.trim().to_string())
}
