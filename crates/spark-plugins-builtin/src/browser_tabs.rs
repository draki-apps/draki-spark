//! Live open tabs across running Chromium browsers and Safari.
//!
//! Closed browsers are never launched. AppleScript is bounded to 350ms and the
//! child is killed on drop if it outlives that budget.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::browser_config::{BrowserSourceStore, EnabledBrowsers};
use crate::util::{self, BuiltinPlugin, ItemDraft};

/// On-disk browser switches (`browser_sources.json`), shared with history and bookmarks.
type BrowserSourcesConfig = BrowserSourceStore;

const FRONTMOST_BOOST: i64 = 2_000;
const FIELD_SEP: char = '\u{1f}';
const RECORD_SEP: char = '\u{1e}';

const GLOBAL_QUERIES: &[&str] = &["标签页", "标签", "切换标签", "tabs", "open tabs"];

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "browser-tabs",
    name: "Browser Tabs",
    description: "Search and switch open tabs across running browsers",
    trigger: "tab",
    icon_key: "globe",
    accent_hex: "#3B82F6",
    category: "Browser",
    placeholder: "Search open browser tabs by title or URL",
    debounce_ms: 60,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowserEngine {
    Chromium,
    Safari,
}

#[derive(Debug, Clone, Copy)]
struct BrowserSpec {
    id: &'static str,
    name: &'static str,
    bundle_id: &'static str,
    app_name: &'static str,
    aliases: &'static [&'static str],
    engine: BrowserEngine,
}

const BROWSERS: &[BrowserSpec] = &[
    BrowserSpec {
        id: "chrome",
        name: "Chrome",
        bundle_id: "com.google.Chrome",
        app_name: "Google Chrome",
        aliases: &["Google Chrome", "Chrome"],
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

/// The single frontmost webpage, used to seed a QR code the moment Spark is summoned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveBrowserTab {
    pub browser_id: String,
    pub browser_name: String,
    pub bundle_id: String,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct FocusPayload {
    bundle_id: String,
    window_index: u32,
    tab_index: u32,
}

/// A browser that can list, probe, and focus its own open tabs.
pub trait BrowserTabProvider: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn bundle_id(&self) -> &'static str;
    fn list_tabs(&self) -> Vec<BrowserTab>;
    fn active_tab(&self) -> Option<ActiveBrowserTab>;
    fn focus_tab(&self, window_index: u32, tab_index: u32) -> anyhow::Result<()>;
}

/// Chromium-family tabs (Chrome, Arc, Brave, Edge, Vivaldi), parameterized by app name and bundle id.
#[derive(Debug, Clone, Copy)]
pub struct ChromiumTabProvider {
    browser_id: &'static str,
    browser_name: &'static str,
    bundle_id: &'static str,
    app_name: &'static str,
}

impl ChromiumTabProvider {
    pub const fn new(
        browser_id: &'static str,
        browser_name: &'static str,
        bundle_id: &'static str,
        app_name: &'static str,
    ) -> Self {
        Self {
            browser_id,
            browser_name,
            bundle_id,
            app_name,
        }
    }
}

impl BrowserTabProvider for ChromiumTabProvider {
    fn id(&self) -> &'static str {
        self.browser_id
    }

    fn name(&self) -> &'static str {
        self.browser_name
    }

    fn bundle_id(&self) -> &'static str {
        self.bundle_id
    }

    fn list_tabs(&self) -> Vec<BrowserTab> {
        load_tabs(
            BrowserEngine::Chromium,
            self.browser_id,
            self.browser_name,
            self.bundle_id,
            self.app_name,
        )
    }

    fn active_tab(&self) -> Option<ActiveBrowserTab> {
        load_active_tab(
            BrowserEngine::Chromium,
            self.browser_id,
            self.browser_name,
            self.bundle_id,
            self.app_name,
        )
    }

    fn focus_tab(&self, window_index: u32, tab_index: u32) -> anyhow::Result<()> {
        let Some(spec) = resolve_browser(Some(self.bundle_id), Some(self.app_name)) else {
            anyhow::bail!("unsupported browser");
        };
        focus_browser(*spec, window_index, tab_index)
    }
}

/// Safari tabs. Listing uses `tabs of window` and the selected tab is `current tab of window`.
#[derive(Debug, Clone, Copy)]
pub struct SafariTabProvider;

impl SafariTabProvider {
    pub const fn new() -> Self {
        Self
    }
}

impl BrowserTabProvider for SafariTabProvider {
    fn id(&self) -> &'static str {
        "safari"
    }

    fn name(&self) -> &'static str {
        "Safari"
    }

    fn bundle_id(&self) -> &'static str {
        "com.apple.Safari"
    }

    fn list_tabs(&self) -> Vec<BrowserTab> {
        load_tabs(
            BrowserEngine::Safari,
            self.id(),
            self.name(),
            self.bundle_id(),
            "Safari",
        )
    }

    fn active_tab(&self) -> Option<ActiveBrowserTab> {
        load_active_tab(
            BrowserEngine::Safari,
            self.id(),
            self.name(),
            self.bundle_id(),
            "Safari",
        )
    }

    fn focus_tab(&self, window_index: u32, tab_index: u32) -> anyhow::Result<()> {
        let Some(spec) = resolve_browser(Some(self.bundle_id()), None) else {
            anyhow::bail!("unsupported browser");
        };
        focus_browser(*spec, window_index, tab_index)
    }
}

/// Search and switch open tabs across every running, enabled browser.
pub struct BrowserTabsPlugin {
    frontmost_browser: Mutex<Option<String>>,
    active_tab: Mutex<Option<ActiveBrowserTab>>,
    sources: Arc<BrowserSourcesConfig>,
}

impl BrowserTabsPlugin {
    pub(crate) fn new(sources: Arc<BrowserSourcesConfig>) -> Self {
        Self {
            frontmost_browser: Mutex::new(None),
            active_tab: Mutex::new(None),
            sources,
        }
    }

    /// Bundle id of the browser that was frontmost when Spark was summoned.
    pub fn set_frontmost_browser(&self, bundle_id: Option<String>) {
        let normalized = bundle_id
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        *util::lock(&self.frontmost_browser) = normalized;
    }

    /// Remember the probed frontmost webpage (for example so QR can render it immediately).
    pub fn set_active_tab(&self, tab: Option<ActiveBrowserTab>) {
        let usable = tab.filter(|tab| usable_page_url(&tab.url));
        *util::lock(&self.active_tab) = usable;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn active_tab(&self) -> Option<ActiveBrowserTab> {
        util::lock(&self.active_tab).clone()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() || !query_accepted(ctx) {
            return Vec::new();
        }
        let query = tab_query_text(ctx);
        let enabled = self.sources.snapshot();
        let cancel_for_load = cancel.clone();
        let tabs = util::blocking(cancel, move || collect_open_tabs(enabled, &cancel_for_load))
            .await
            .unwrap_or_default();
        if cancel.is_cancelled() {
            return Vec::new();
        }
        self.items_for_tabs(&tabs, &query, ctx.limit)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "focus" {
            anyhow::bail!("unsupported browser tabs action `{action_id}`");
        }
        let Some(target) = decode_focus_payload(payload) else {
            anyhow::bail!("invalid tab target");
        };
        let Some(spec) = resolve_browser(Some(&target.bundle_id), None) else {
            anyhow::bail!("invalid tab target");
        };
        if !self.sources.snapshot().allows(spec.id) {
            anyhow::bail!("browser source disabled");
        }
        let switched = util::blocking(cancel, move || {
            provider_from_spec(spec).focus_tab(target.window_index, target.tab_index)
        })
        .await
        .ok_or_else(|| anyhow::anyhow!("cancelled"))?;
        switched.map(|()| util::outcome(format!("Switched to {}", spec.name), true))
    }

    fn items_for_tabs(&self, tabs: &[BrowserTab], query: &str, limit: usize) -> Vec<SearchItem> {
        let frontmost = util::lock(&self.frontmost_browser).clone();
        items_from_tabs(tabs, query, frontmost.as_deref(), limit)
    }
}

impl BuiltinPlugin for BrowserTabsPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

/// Exact global keywords that should open the tab switcher without the `tab` trigger.
pub fn matches_global_query(query: &str) -> bool {
    let normalized = query.trim().to_ascii_lowercase();
    !normalized.is_empty()
        && GLOBAL_QUERIES
            .iter()
            .any(|candidate| *candidate == normalized)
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
    provider_from_spec(spec).active_tab()
}

fn resolve_browser(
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

fn provider_from_spec(spec: &BrowserSpec) -> Box<dyn BrowserTabProvider> {
    match spec.engine {
        BrowserEngine::Safari => Box::new(SafariTabProvider::new()),
        BrowserEngine::Chromium => Box::new(ChromiumTabProvider::new(
            spec.id,
            spec.name,
            spec.bundle_id,
            spec.app_name,
        )),
    }
}

fn providers() -> Vec<Box<dyn BrowserTabProvider>> {
    BROWSERS.iter().map(provider_from_spec).collect()
}

fn collect_open_tabs(enabled: EnabledBrowsers, cancel: &CancellationToken) -> Vec<BrowserTab> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let mut tabs = Vec::new();
    for provider in providers() {
        if cancel.is_cancelled() {
            break;
        }
        if !enabled.allows(provider.id()) {
            continue;
        }
        tabs.extend(provider.list_tabs());
    }
    tabs
}

fn load_tabs(
    engine: BrowserEngine,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
    app_name: &str,
) -> Vec<BrowserTab> {
    let output = tab_list_output(engine, app_name);
    parse_tab_list(&output, browser_id, browser_name, bundle_id)
}

fn load_active_tab(
    engine: BrowserEngine,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
    app_name: &str,
) -> Option<ActiveBrowserTab> {
    let output = active_tab_output(engine, app_name);
    parse_active_tab(&output, browser_id, browser_name, bundle_id)
}

fn tab_list_output(engine: BrowserEngine, app_name: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        macos_bridge::tab_list_output(engine, app_name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _unused = (engine, app_name);
        String::new()
    }
}

fn active_tab_output(engine: BrowserEngine, app_name: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        macos_bridge::active_tab_output(engine, app_name)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _unused = (engine, app_name);
        String::new()
    }
}

fn focus_browser(spec: BrowserSpec, window_index: u32, tab_index: u32) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos_bridge::focus_browser(spec, window_index, tab_index)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _unused = (spec, window_index, tab_index);
        anyhow::bail!("browser tab switching is unavailable on this platform")
    }
}

pub(crate) fn parse_tab_list(
    output: &str,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
) -> Vec<BrowserTab> {
    let mut tabs = Vec::new();
    for record in output.split(RECORD_SEP) {
        if record.trim().is_empty() {
            continue;
        }
        let mut parts = record.splitn(5, FIELD_SEP);
        let Some(window_raw) = parts.next() else {
            continue;
        };
        let Some(tab_raw) = parts.next() else {
            continue;
        };
        let Some(active_raw) = parts.next() else {
            continue;
        };
        let Some(url_raw) = parts.next() else {
            continue;
        };
        let Some(title_raw) = parts.next() else {
            continue;
        };
        let Ok(window_index) = window_raw.trim().parse::<u32>() else {
            continue;
        };
        let Ok(tab_index) = tab_raw.trim().parse::<u32>() else {
            continue;
        };
        if window_index == 0 || tab_index == 0 {
            continue;
        }
        let url = url_raw.trim().to_owned();
        if url.is_empty() {
            continue;
        }
        tabs.push(BrowserTab {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            bundle_id: bundle_id.to_owned(),
            window_index,
            tab_index,
            title: trim_wrapping_newlines(title_raw).to_owned(),
            url,
            is_active: is_active_marker(active_raw),
        });
    }
    tabs
}

fn parse_active_tab(
    output: &str,
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
) -> Option<ActiveBrowserTab> {
    let output = output.trim_matches(['\r', '\n', '\0']);
    if output.trim().is_empty() {
        return None;
    }
    if output.contains(RECORD_SEP) || output.matches(FIELD_SEP).count() >= 4 {
        let tabs = parse_tab_list(output, browser_id, browser_name, bundle_id);
        let tab = tabs
            .iter()
            .find(|tab| tab.is_active)
            .or_else(|| (tabs.len() == 1).then(|| &tabs[0]))?;
        return active_from_parts(browser_id, browser_name, bundle_id, &tab.title, &tab.url);
    }
    let (title, url) = output.split_once(FIELD_SEP)?;
    active_from_parts(browser_id, browser_name, bundle_id, title, url)
}

fn active_from_parts(
    browser_id: &str,
    browser_name: &str,
    bundle_id: &str,
    title: &str,
    url: &str,
) -> Option<ActiveBrowserTab> {
    let url = url.trim();
    if !usable_page_url(url) {
        return None;
    }
    Some(ActiveBrowserTab {
        browser_id: browser_id.to_owned(),
        browser_name: browser_name.to_owned(),
        bundle_id: bundle_id.to_owned(),
        title: trim_wrapping_newlines(title).to_owned(),
        url: url.to_owned(),
    })
}

fn usable_page_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    lower != "missing value" && !lower.starts_with("about:blank")
}

fn is_active_marker(raw: &str) -> bool {
    matches!(raw.trim(), "1" | "true" | "yes" | "*" | "current")
}

fn trim_wrapping_newlines(text: &str) -> &str {
    text.trim_matches(['\r', '\n'])
}

fn tab_domain(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return String::new();
    };
    let Some(host) = parsed.host_str() else {
        return String::new();
    };
    host.trim_start_matches("www.").to_owned()
}

pub(crate) fn items_from_tabs(
    tabs: &[BrowserTab],
    query: &str,
    frontmost_bundle: Option<&str>,
    limit: usize,
) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for tab in tabs {
        let domain = tab_domain(&tab.url);
        let Some(matched) = scorer.score(&[
            tab.title.as_str(),
            tab.url.as_str(),
            domain.as_str(),
            tab.browser_name.as_str(),
        ]) else {
            continue;
        };
        items.push(tab_item(tab, boosted_score(matched, tab, frontmost_bundle)));
    }
    util::finalize(items, limit)
}

fn boosted_score(match_score: i64, tab: &BrowserTab, frontmost_bundle: Option<&str>) -> i64 {
    match frontmost_bundle
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(frontmost) if tab.bundle_id.eq_ignore_ascii_case(frontmost) => {
            match_score.saturating_add(FRONTMOST_BOOST)
        }
        _ => match_score,
    }
}

fn tab_item(tab: &BrowserTab, score: i64) -> SearchItem {
    let title = if tab.title.trim().is_empty() {
        tab.url.clone()
    } else {
        tab.title.clone()
    };
    let url = tab.url.clone();
    util::draft_item(ItemDraft {
        id: format!(
            "browser-tabs:{}:{}:{}",
            tab.bundle_id, tab.window_index, tab.tab_index
        ),
        title,
        subtitle: format!("{} · {}", tab.browser_name, tab.url),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(tab.url.clone()),
        badge: tab.is_active.then(|| "Active".to_owned()),
        score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: "focus".to_owned(),
            payload: encode_focus_payload(&tab.bundle_id, tab.window_index, tab.tab_index),
        },
        secondary: vec![
            util::named(
                "copy-url",
                "Copy URL",
                "⌘C",
                ItemAction::CopyText { text: url.clone() },
            ),
            util::named(
                "show-qr",
                "Show QR Code",
                "",
                ItemAction::CompleteQuery {
                    query: format!("qr {url}"),
                },
            ),
            util::named("open-url", "Open URL", "", ItemAction::OpenUrl { url }),
        ],
    })
}

pub(crate) fn encode_focus_payload(bundle_id: &str, window_index: u32, tab_index: u32) -> String {
    serde_json::to_string(&FocusPayload {
        bundle_id: bundle_id.to_owned(),
        window_index,
        tab_index,
    })
    .unwrap_or_else(|_| "{}".to_owned())
}

pub(crate) fn decode_focus_payload(payload: &str) -> Option<FocusPayload> {
    let parsed: FocusPayload = serde_json::from_str(payload).ok()?;
    if parsed.window_index == 0 || parsed.tab_index == 0 {
        return None;
    }
    let spec = resolve_browser(Some(&parsed.bundle_id), None)?;
    Some(FocusPayload {
        bundle_id: spec.bundle_id.to_owned(),
        window_index: parsed.window_index,
        tab_index: parsed.tab_index,
    })
}

fn query_accepted(ctx: &QueryContext) -> bool {
    match util::normalized_trigger(ctx) {
        Some(trigger) => trigger.eq_ignore_ascii_case(META.trigger),
        None => {
            let text = util::search_text(ctx).trim();
            text.is_empty() || matches_global_query(text)
        }
    }
}

fn tab_query_text(ctx: &QueryContext) -> String {
    if util::normalized_trigger(ctx).is_some() {
        return util::search_text(ctx).trim().to_owned();
    }
    let text = util::search_text(ctx).trim();
    if matches_global_query(text) {
        String::new()
    } else {
        text.to_owned()
    }
}

#[cfg(target_os = "macos")]
mod macos_bridge {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::io::Read;
    use std::process::{Child, Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    use anyhow::Context;

    use super::{BrowserEngine, BrowserSpec};

    const APPLESCRIPT_TIMEOUT: Duration = Duration::from_millis(350);

    pub(super) fn tab_list_output(engine: BrowserEngine, app_name: &str) -> String {
        let bundle_id = bundle_id_for(engine, app_name);
        if !browser_is_running(bundle_id, app_name) {
            return String::new();
        }
        let Some(script) = list_script(engine, app_name) else {
            return String::new();
        };
        run_osascript(&script).unwrap_or_default()
    }

    pub(super) fn active_tab_output(engine: BrowserEngine, app_name: &str) -> String {
        let bundle_id = bundle_id_for(engine, app_name);
        if !browser_is_running(bundle_id, app_name) {
            return String::new();
        }
        let Some(script) = active_script(engine, app_name) else {
            return String::new();
        };
        run_osascript(&script).unwrap_or_default()
    }

    fn bundle_id_for(engine: BrowserEngine, app_name: &str) -> &'static str {
        super::BROWSERS
            .iter()
            .find(|spec| spec.engine == engine && spec.app_name == app_name)
            .map(|spec| spec.bundle_id)
            .unwrap_or("")
    }

    pub(super) fn focus_browser(
        spec: BrowserSpec,
        window_index: u32,
        tab_index: u32,
    ) -> anyhow::Result<()> {
        if window_index == 0 || tab_index == 0 {
            anyhow::bail!("invalid tab target");
        }
        if !browser_is_running(spec.bundle_id, spec.app_name) {
            anyhow::bail!("{} is not running", spec.name);
        }
        let script = focus_script(spec.engine, spec.app_name, window_index, tab_index)
            .context("invalid browser application name")?;
        run_osascript(&script)?;
        Ok(())
    }

    fn browser_is_running(bundle_id: &str, app_name: &str) -> bool {
        match ns_bundle_is_running(bundle_id) {
            Some(running) => running,
            None => process_name_is_running(app_name),
        }
    }

    fn list_script(engine: BrowserEngine, app_name: &str) -> Option<String> {
        match engine {
            BrowserEngine::Chromium => Some(chromium_list_script(app_name)?),
            BrowserEngine::Safari => Some(safari_list_script()),
        }
    }

    fn active_script(engine: BrowserEngine, app_name: &str) -> Option<String> {
        match engine {
            BrowserEngine::Chromium => chromium_active_script(app_name),
            BrowserEngine::Safari => Some(safari_active_script()),
        }
    }

    fn focus_script(
        engine: BrowserEngine,
        app_name: &str,
        window_index: u32,
        tab_index: u32,
    ) -> Option<String> {
        match engine {
            BrowserEngine::Chromium => chromium_focus_script(app_name, window_index, tab_index),
            BrowserEngine::Safari => Some(safari_focus_script(window_index, tab_index)),
        }
    }

    fn chromium_list_script(app_name: &str) -> Option<String> {
        let app = script_app_name(app_name)?;
        Some(format!(
            r#"tell application "{app}"
  set fieldSep to character id 31
  set recordSep to character id 30
  set output to ""
  set windowIndex to 0
  repeat with w in windows
    set windowIndex to windowIndex + 1
    set activeIndex to 0
    try
      set activeIndex to active tab index of w
    end try
    set tabIndex to 0
    repeat with t in tabs of w
      set tabIndex to tabIndex + 1
      set marker to "0"
      if tabIndex is activeIndex and windowIndex is 1 then set marker to "1"
      set tabUrl to ""
      set tabTitle to ""
      try
        set tabUrl to URL of t
      end try
      try
        set tabTitle to title of t
      end try
      set output to output & (windowIndex as text) & fieldSep & (tabIndex as text) & fieldSep & marker & fieldSep & tabUrl & fieldSep & tabTitle & recordSep
    end repeat
  end repeat
  return output
end tell"#
        ))
    }

    fn safari_list_script() -> String {
        r#"tell application "Safari"
  set fieldSep to character id 31
  set recordSep to character id 30
  set output to ""
  set windowIndex to 0
  repeat with w in windows
    set windowIndex to windowIndex + 1
    set activeIndex to 0
    try
      set activeIndex to index of current tab of w
    end try
    set tabIndex to 0
    repeat with t in tabs of w
      set tabIndex to tabIndex + 1
      set marker to "0"
      if tabIndex is activeIndex and windowIndex is 1 then set marker to "1"
      set tabUrl to ""
      set tabTitle to ""
      try
        set tabUrl to URL of t
      end try
      try
        set tabTitle to name of t
      end try
      set output to output & (windowIndex as text) & fieldSep & (tabIndex as text) & fieldSep & marker & fieldSep & tabUrl & fieldSep & tabTitle & recordSep
    end repeat
  end repeat
  return output
end tell"#
            .to_owned()
    }

    fn chromium_active_script(app_name: &str) -> Option<String> {
        let app = script_app_name(app_name)?;
        Some(format!(
            r#"tell application "{app}"
  if (count of windows) is 0 then return ""
  set t to active tab of front window
  set tabUrl to ""
  set tabTitle to ""
  try
    set tabUrl to URL of t
  end try
  try
    set tabTitle to title of t
  end try
  return tabTitle & (character id 31) & tabUrl
end tell"#
        ))
    }

    fn safari_active_script() -> String {
        r#"tell application "Safari"
  if (count of windows) is 0 then return ""
  set t to current tab of front window
  set tabUrl to ""
  set tabTitle to ""
  try
    set tabUrl to URL of t
  end try
  try
    set tabTitle to name of t
  end try
  return tabTitle & (character id 31) & tabUrl
end tell"#
            .to_owned()
    }

    fn chromium_focus_script(app_name: &str, window_index: u32, tab_index: u32) -> Option<String> {
        let app = script_app_name(app_name)?;
        Some(format!(
            r#"tell application "{app}"
  activate
  set index of window {window_index} to 1
  set active tab index of front window to {tab_index}
end tell"#
        ))
    }

    fn safari_focus_script(window_index: u32, tab_index: u32) -> String {
        format!(
            r#"tell application "Safari"
  activate
  set index of window {window_index} to 1
  set current tab of front window to tab {tab_index} of front window
end tell"#
        )
    }

    fn script_app_name(app_name: &str) -> Option<&str> {
        let safe = !app_name.is_empty()
            && app_name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == ' ');
        safe.then_some(app_name)
    }

    /// Kills the AppleScript child if it is still running when dropped (timeout or cancel).
    struct KillOnDrop {
        child: Option<Child>,
        armed: bool,
    }

    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if !self.armed {
                return;
            }
            if let Some(child) = self.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn run_osascript(script: &str) -> anyhow::Result<String> {
        let mut spawned = Command::new("/usr/bin/osascript")
            .arg("-e")
            .arg(script)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("failed to run osascript")?;
        let mut stdout = spawned.stdout.take().context("osascript stdout")?;
        let mut stderr = spawned.stderr.take().context("osascript stderr")?;
        let stdout_task = thread::spawn(move || read_pipe(&mut stdout));
        let stderr_task = thread::spawn(move || read_pipe(&mut stderr));
        let mut guard = KillOnDrop {
            child: Some(spawned),
            armed: true,
        };
        let started = Instant::now();
        let finished = loop {
            let Some(process) = guard.child.as_mut() else {
                break None;
            };
            match process.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if started.elapsed() >= APPLESCRIPT_TIMEOUT => break None,
                Ok(None) => thread::sleep(Duration::from_millis(10)),
                Err(err) => {
                    drop(guard);
                    let _ = stdout_task.join();
                    let _ = stderr_task.join();
                    return Err(err).context("osascript wait");
                }
            }
        };
        if finished.is_some() {
            guard.armed = false;
        }
        drop(guard);
        let stdout = stdout_task.join().unwrap_or_default();
        let stderr = stderr_task.join().unwrap_or_default();
        let Some(status) = finished else {
            anyhow::bail!("osascript timed out");
        };
        if !status.success() {
            let detail = String::from_utf8_lossy(&stderr);
            anyhow::bail!(
                "osascript exited with an error: {}",
                crate::util::truncate_chars(detail.trim(), 180)
            );
        }
        String::from_utf8(stdout).context("osascript output was not utf-8")
    }

    fn read_pipe(pipe: &mut impl Read) -> Vec<u8> {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        bytes
    }

    fn process_name_is_running(app_name: &str) -> bool {
        if app_name.is_empty() || app_name.contains('\0') {
            return false;
        }
        Command::new("/usr/bin/pgrep")
            .args(["-x", app_name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn ns_bundle_is_running(bundle_id: &str) -> Option<bool> {
        let appkit_version = unsafe { NSAppKitVersionNumber };
        if appkit_version <= 0.0 {
            return None;
        }
        let bundle = CString::new(bundle_id).ok()?;
        unsafe {
            let _pool = AutoreleasePool::new()?;
            let class = class(c"NSRunningApplication")?;
            let bundle_text = ns_string(bundle.as_ptr())?;
            let apps = msg1(
                class,
                sel(c"runningApplicationsWithBundleIdentifier:"),
                bundle_text,
            );
            if apps.is_null() {
                return None;
            }
            let count = msg0_usize(apps, sel(c"count"));
            if count == 0 {
                return Some(false);
            }
            if count > 64 {
                return None;
            }
            let app = msg_index(apps, sel(c"objectAtIndex:"), 0);
            if app.is_null() {
                return None;
            }
            let actual = ns_utf8(msg0(app, sel(c"bundleIdentifier")))?;
            Some(actual.eq_ignore_ascii_case(bundle_id))
        }
    }

    struct AutoreleasePool(*mut c_void);

    impl AutoreleasePool {
        fn new() -> Option<Self> {
            let pool = unsafe { objc_autoreleasePoolPush() };
            if pool.is_null() {
                None
            } else {
                Some(Self(pool))
            }
        }
    }

    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    unsafe fn class(name: &CStr) -> Option<*mut c_void> {
        unsafe {
            let value = objc_getClass(name.as_ptr());
            if value.is_null() { None } else { Some(value) }
        }
    }

    fn sel(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn ns_string(bytes: *const c_char) -> Option<*mut c_void> {
        unsafe {
            let value = msg_cstr(class(c"NSString")?, sel(c"stringWithUTF8String:"), bytes);
            if value.is_null() { None } else { Some(value) }
        }
    }

    unsafe fn ns_utf8(value: *mut c_void) -> Option<String> {
        unsafe {
            if value.is_null() {
                return None;
            }
            let ptr = msg0(value, sel(c"UTF8String")) as *const c_char;
            if ptr.is_null() {
                return None;
            }
            Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
        }
    }

    unsafe fn msg0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg0_usize(recv: *mut c_void, selector: *const c_void) -> usize {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector)
        }
    }

    unsafe fn msg1(recv: *mut c_void, selector: *const c_void, arg: *mut c_void) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg)
        }
    }

    unsafe fn msg_cstr(
        recv: *mut c_void,
        selector: *const c_void,
        arg: *const c_char,
    ) -> *mut c_void {
        unsafe {
            type Func =
                unsafe extern "C" fn(*mut c_void, *const c_void, *const c_char) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, arg)
        }
    }

    unsafe fn msg_index(recv: *mut c_void, selector: *const c_void, index: usize) -> *mut c_void {
        unsafe {
            type Func = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
            let func: Func = std::mem::transmute(objc_msgSend as *const ());
            func(recv, selector, index)
        }
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSAppKitVersionNumber: f64;
    }

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use spark_core::{ItemAction, QueryContext};
    use tokio_util::sync::CancellationToken;

    use super::*;

    fn record(window: u32, tab: u32, active: bool, url: &str, title: &str) -> String {
        format!(
            "{window}{FIELD_SEP}{tab}{FIELD_SEP}{marker}{FIELD_SEP}{url}{FIELD_SEP}{title}{RECORD_SEP}",
            marker = if active { "1" } else { "0" },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn tab(
        browser_id: &str,
        browser_name: &str,
        bundle_id: &str,
        window_index: u32,
        tab_index: u32,
        title: &str,
        url: &str,
        is_active: bool,
    ) -> BrowserTab {
        BrowserTab {
            browser_id: browser_id.to_owned(),
            browser_name: browser_name.to_owned(),
            bundle_id: bundle_id.to_owned(),
            window_index,
            tab_index,
            title: title.to_owned(),
            url: url.to_owned(),
            is_active,
        }
    }

    fn score_named(items: &[SearchItem], bundle_fragment: &str) -> i64 {
        items
            .iter()
            .find(|item| item.id.contains(bundle_fragment))
            .map(|item| item.score)
            .unwrap_or_default()
    }

    fn test_plugin() -> (tempfile::TempDir, BrowserTabsPlugin) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        let plugin = BrowserTabsPlugin::new(Arc::new(BrowserSourceStore::new(&path)));
        (dir, plugin)
    }

    #[test]
    fn parses_chromium_windows_active_marker_and_rich_titles() {
        let title = "Pipeline | 标签\t页\n第二行";
        let output = format!(
            "{}{}{}",
            record(1, 1, false, "https://example.com/a", title),
            record(1, 2, true, "https://docs.rs/tokio", "Tokio 中文"),
            record(2, 1, false, "https://news.ycombinator.com", "Second window"),
        );
        let skipped = format!("{output}{}", record(2, 2, false, "   ", "empty"));
        let tabs = parse_tab_list(&skipped, "chrome", "Chrome", "com.google.Chrome");
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[0].browser_id, "chrome");
        assert_eq!(tabs[0].bundle_id, "com.google.Chrome");
        assert_eq!(tabs[0].window_index, 1);
        assert_eq!(tabs[0].tab_index, 1);
        assert!(!tabs[0].is_active);
        assert_eq!(tabs[0].title, title);
        assert!(tabs[0].title.contains('\t'));
        assert!(tabs[0].title.contains('|'));
        assert!(tabs[0].title.contains('标'));
        assert!(tabs[1].is_active);
        assert_eq!(tabs[1].title, "Tokio 中文");
        assert_eq!(tabs[1].url, "https://docs.rs/tokio");
        assert_eq!(tabs[2].window_index, 2);
        assert_eq!(tabs[2].tab_index, 1);
        assert!(!tabs[2].is_active);
    }

    #[test]
    fn parses_safari_tabs_of_window_output() {
        let title = "Safari\t当前|标签";
        let output = format!(
            "{}{}",
            record(1, 1, true, "https://www.apple.com/cn", title),
            record(2, 3, false, "https://developer.apple.com", "Developer"),
        );
        let tabs = parse_tab_list(&output, "safari", "Safari", "com.apple.Safari");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].browser_id, "safari");
        assert_eq!(tabs[0].browser_name, "Safari");
        assert_eq!(tabs[0].bundle_id, "com.apple.Safari");
        assert!(tabs[0].is_active);
        assert_eq!(tabs[0].title, title);
        assert_eq!(tabs[1].window_index, 2);
        assert_eq!(tabs[1].tab_index, 3);
        assert!(!tabs[1].is_active);
        assert_eq!(tabs[1].title, "Developer");
    }

    #[test]
    fn parses_active_tab_and_ignores_blank_pages() {
        let parsed = parse_active_tab(
            "Tokio 中文\u{1f}https://docs.rs/tokio\n",
            "chrome",
            "Chrome",
            "com.google.Chrome",
        )
        .unwrap();
        assert_eq!(parsed.title, "Tokio 中文");
        assert_eq!(parsed.url, "https://docs.rs/tokio");
        assert_eq!(parsed.bundle_id, "com.google.Chrome");

        let piped = format!("A\tB|中文{FIELD_SEP}https://example.com/路径");
        let rich = parse_active_tab(&piped, "chrome", "Chrome", "com.google.Chrome").unwrap();
        assert_eq!(rich.title, "A\tB|中文");
        assert_eq!(rich.url, "https://example.com/路径");

        for blank in [
            "",
            "   \n",
            "空白\u{1f}about:blank",
            "空白\u{1f}About:Blank#blocked",
            "空白\u{1f}  ",
            "空白\u{1f}missing value",
            &record(1, 1, true, "about:blank", "New Tab"),
            &record(1, 1, true, "", "No URL"),
        ] {
            assert!(
                parse_active_tab(blank, "chrome", "Chrome", "com.google.Chrome").is_none(),
                "expected blank output to be ignored: {blank:?}"
            );
        }
    }

    #[test]
    fn matches_frontmost_browsers_and_rejects_finder() {
        for bundle in [
            "com.google.Chrome",
            "company.thebrowser.Browser",
            "com.apple.Safari",
            "com.brave.Browser",
            "com.microsoft.edgemac",
            "com.vivaldi.Vivaldi",
            "COM.GOOGLE.CHROME",
        ] {
            assert!(
                is_supported_browser(Some(bundle), None),
                "bundle should match: {bundle}"
            );
        }
        assert!(!is_supported_browser(Some("com.apple.finder"), None));
        assert!(!is_supported_browser(
            Some("com.apple.finder"),
            Some("Finder")
        ));
        assert!(!is_supported_browser(None, Some("Finder")));
        assert!(!is_supported_browser(None, Some("Google Chrome Helper")));
        assert!(!is_supported_browser(
            Some("com.google.Chrome.helper"),
            None
        ));
        assert!(!is_supported_browser(None, None));
        assert!(is_supported_browser(None, Some("Google Chrome")));
        assert!(is_supported_browser(None, Some("google chrome.app")));
        assert!(is_supported_browser(None, Some("Brave Browser")));
        assert!(is_supported_browser(None, Some("Microsoft Edge")));
        assert!(is_supported_browser(None, Some("Safari")));
        assert!(is_supported_browser(
            Some("com.apple.Safari"),
            Some("Finder")
        ));
        assert!(probe_active_tab_for_app(Some("com.apple.finder"), Some("Finder")).is_none());
        assert!(probe_active_tab_for_app(None, None).is_none());
    }

    #[test]
    fn ranks_frontmost_browser_and_wires_qr_action() {
        let tabs = vec![
            tab(
                "safari",
                "Safari",
                "com.apple.Safari",
                1,
                1,
                "Rust 语言",
                "https://www.rust-lang.org/zh-CN",
                false,
            ),
            tab(
                "chrome",
                "Chrome",
                "com.google.Chrome",
                1,
                2,
                "Rust 语言",
                "https://www.rust-lang.org/zh-CN",
                true,
            ),
            tab(
                "arc",
                "Arc",
                "company.thebrowser.Browser",
                1,
                1,
                "Tokio",
                "https://docs.rs/tokio",
                false,
            ),
        ];
        let plain = items_from_tabs(&tabs, "rust", None, 10);
        let boosted = items_from_tabs(&tabs, "rust", Some("  COM.GOOGLE.CHROME "), 10);
        assert_eq!(
            score_named(&boosted, "com.google.Chrome") - score_named(&plain, "com.google.Chrome"),
            FRONTMOST_BOOST
        );
        assert_eq!(
            score_named(&boosted, "com.apple.Safari"),
            score_named(&plain, "com.apple.Safari")
        );
        assert!(boosted[0].id.contains("com.google.Chrome"));
        assert_eq!(boosted[0].badge.as_deref(), Some("Active"));
        assert!(
            boosted
                .iter()
                .find(|item| item.id.contains("com.apple.Safari"))
                .unwrap()
                .badge
                .is_none()
        );

        match &boosted[0].primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "browser-tabs");
                assert_eq!(action_id, "focus");
                let decoded = decode_focus_payload(payload).unwrap();
                assert_eq!(decoded.bundle_id, "com.google.Chrome");
                assert_eq!(decoded.window_index, 1);
                assert_eq!(decoded.tab_index, 2);
            }
            other => panic!("expected focus action, got {other:?}"),
        }
        let qr = boosted[0]
            .secondary_actions
            .iter()
            .find(|action| action.label == "Show QR Code")
            .unwrap();
        assert_eq!(qr.id, "show-qr");
        match &qr.action {
            ItemAction::CompleteQuery { query } => {
                assert_eq!(query, "qr https://www.rust-lang.org/zh-CN")
            }
            other => panic!("expected QR query, got {other:?}"),
        }
        assert!(boosted[0].secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::CopyText { text } if text == "https://www.rust-lang.org/zh-CN")
        }));
        assert!(boosted[0].secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::OpenUrl { url } if url == "https://www.rust-lang.org/zh-CN")
        }));

        let by_domain = items_from_tabs(&tabs, "docs.rs", None, 10);
        assert_eq!(by_domain.len(), 1);
        assert!(by_domain[0].id.contains("company.thebrowser.Browser"));
        let by_browser = items_from_tabs(&tabs, "safari", None, 10);
        assert!(by_browser.iter().all(|item| item.id.contains("Safari")));
        assert!(items_from_tabs(&tabs, "zzzz-no-such-tab", None, 10).is_empty());
    }

    #[test]
    fn focus_payload_round_trips_and_rejects_invalid_targets() {
        let payload = encode_focus_payload("com.vivaldi.Vivaldi", 2, 4);
        let decoded = decode_focus_payload(&payload).unwrap();
        assert_eq!(
            decoded,
            FocusPayload {
                bundle_id: "com.vivaldi.Vivaldi".to_owned(),
                window_index: 2,
                tab_index: 4,
            }
        );
        let canonical = decode_focus_payload(
            r#"{"bundle_id":" COM.MICROSOFT.EDGEMAC ","window_index":3,"tab_index":1}"#,
        )
        .unwrap();
        assert_eq!(canonical.bundle_id, "com.microsoft.edgemac");
        assert_eq!(canonical.window_index, 3);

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
                decode_focus_payload(invalid).is_none(),
                "expected invalid payload: {invalid}"
            );
        }
    }

    #[test]
    fn global_keywords_are_exact() {
        for query in [
            "标签页",
            "标签",
            "切换标签",
            "tabs",
            "open tabs",
            "Tabs",
            "  Open Tabs  ",
        ] {
            assert!(matches_global_query(query), "should match {query}");
        }
        for query in [
            "",
            "tab",
            "tablet",
            "open",
            "浏览器",
            "chrome tabs",
            "标签页们",
            "切换标签页",
        ] {
            assert!(!matches_global_query(query), "should not match {query}");
        }
    }

    #[test]
    fn disabled_browser_sources_are_skipped_and_frontmost_is_stored() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(BrowserSourceStore::new(dir.path()));
        store.set_enabled("safari", false).unwrap();
        store.set_enabled("arc", false).unwrap();
        let enabled = store.snapshot();
        let allowed: Vec<_> = providers()
            .into_iter()
            .filter(|provider| enabled.allows(provider.id()))
            .map(|provider| provider.id().to_owned())
            .collect();
        assert!(allowed.iter().any(|id| id == "chrome"));
        assert!(allowed.iter().any(|id| id == "brave"));
        assert!(!allowed.iter().any(|id| id == "safari"));
        assert!(!allowed.iter().any(|id| id == "arc"));

        let plugin = BrowserTabsPlugin::new(Arc::clone(&store));
        plugin.set_frontmost_browser(Some("  com.google.Chrome  ".into()));
        plugin.set_active_tab(Some(ActiveBrowserTab {
            browser_id: "chrome".to_owned(),
            browser_name: "Chrome".to_owned(),
            bundle_id: "com.google.Chrome".to_owned(),
            title: "Rust".to_owned(),
            url: "https://www.rust-lang.org".to_owned(),
        }));
        assert_eq!(
            plugin.active_tab().unwrap().url,
            "https://www.rust-lang.org"
        );
        plugin.set_active_tab(Some(ActiveBrowserTab {
            browser_id: "chrome".to_owned(),
            browser_name: "Chrome".to_owned(),
            bundle_id: "com.google.Chrome".to_owned(),
            title: "Blank".to_owned(),
            url: "about:blank".to_owned(),
        }));
        assert!(plugin.active_tab().is_none());

        let tabs = vec![
            tab(
                "safari",
                "Safari",
                "com.apple.Safari",
                1,
                1,
                "Rust 语言",
                "https://www.rust-lang.org",
                false,
            ),
            tab(
                "chrome",
                "Chrome",
                "com.google.Chrome",
                1,
                1,
                "Rust 语言",
                "https://www.rust-lang.org",
                true,
            ),
        ];
        let ranked = plugin.items_for_tabs(&tabs, "rust", 10);
        assert!(ranked[0].id.contains("com.google.Chrome"));
        assert_eq!(ranked[0].badge.as_deref(), Some("Active"));
        plugin.set_frontmost_browser(Some("   ".into()));
        let cleared = plugin.items_for_tabs(&tabs, "rust", 10);
        assert!(cleared[0].id.contains("com.apple.Safari"));
    }

    #[test]
    fn meta_describes_the_tab_switcher() {
        assert_eq!(META.id, "browser-tabs");
        assert_eq!(META.name, "Browser Tabs");
        assert_eq!(
            META.description,
            "Search and switch open tabs across running browsers"
        );
        assert_eq!(META.trigger, "tab");
        assert_eq!(META.icon_key, "globe");
        assert_eq!(META.accent_hex, "#3B82F6");
        assert_eq!(META.category, "Browser");
        assert_eq!(META.placeholder, "Search open browser tabs by title or URL");
        assert_eq!(META.debounce_ms, 60);
        let (_dir, plugin) = test_plugin();
        assert_eq!(BuiltinPlugin::meta(&plugin).id, META.id);
    }

    #[tokio::test]
    async fn execute_validates_focus_payload_without_touching_browsers() {
        let (_dir, plugin) = test_plugin();
        let cancel = CancellationToken::new();
        let invalid = plugin
            .run_execute("focus", "{}", &cancel)
            .await
            .unwrap_err();
        assert!(invalid.to_string().contains("invalid"));
        let finder = plugin
            .run_execute(
                "focus",
                r#"{"bundle_id":"com.apple.finder","window_index":1,"tab_index":1}"#,
                &cancel,
            )
            .await
            .unwrap_err();
        assert!(finder.to_string().contains("invalid"));
        let zero = plugin
            .run_execute(
                "focus",
                r#"{"bundle_id":"com.apple.Safari","window_index":0,"tab_index":2}"#,
                &cancel,
            )
            .await
            .unwrap_err();
        assert!(zero.to_string().contains("invalid"));
        let unsupported = plugin.run_execute("copy", "", &cancel).await.unwrap_err();
        assert!(unsupported.to_string().contains("unsupported"));

        let ctx = QueryContext {
            generation: 1,
            raw_query: "win notes".to_owned(),
            trigger: Some("win".to_owned()),
            terms: "notes".to_owned(),
            limit: 10,
        };
        assert!(plugin.run_query(&ctx, &cancel).await.is_empty());
    }
}
