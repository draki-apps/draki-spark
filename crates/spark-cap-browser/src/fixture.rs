//! BDD fixture adapters for live browser tabs, active tab probes, and page HTML.

use spark_core::bdd_fixture::{BddFixtureRuntime, FixtureBrowserTab};
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use crate::catalog::{ActiveBrowserTab, BROWSERS, BrowserSpec, BrowserTab, resolve_browser};
use crate::html::{ActiveTabPage, MAX_EXTRACTED_HTML_BYTES, clamp_html_utf8};
use crate::parse::{
    MAX_TOTAL_OPEN_TABS, sanitize_listed_url, sanitize_page_url, sanitize_tab_title,
};
use crate::sort::sort_open_tabs;

pub(crate) fn resolve_fixture_browser(raw: &str) -> Option<&'static BrowserSpec> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(spec) = resolve_browser(Some(trimmed), Some(trimmed)) {
        return Some(spec);
    }
    BROWSERS
        .iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(trimmed))
}

pub(crate) fn list_open_tabs(
    fixture: &BddFixtureRuntime,
    enabled: EnabledBrowsers,
) -> Option<Vec<BrowserTab>> {
    let raw_tabs = fixture.browser_tabs()?;
    let mut tabs: Vec<BrowserTab> = raw_tabs
        .into_iter()
        .filter_map(|tab| {
            let spec = resolve_fixture_browser(&tab.browser)?;
            if !enabled.allows(spec.id) {
                return None;
            }
            to_browser_tab(spec, tab)
        })
        .take(MAX_TOTAL_OPEN_TABS)
        .collect();
    sort_open_tabs(&mut tabs, None);
    Some(tabs)
}

pub(crate) fn probe_active_tab(
    fixture: &BddFixtureRuntime,
    spec: &BrowserSpec,
) -> Option<ActiveBrowserTab> {
    if let Some(active) = fixture.active_browser_tab()
        && resolve_fixture_browser(&active.browser).is_some_and(|cand| cand.id == spec.id)
    {
        return to_active_tab(spec, active);
    }
    let tabs = fixture.browser_tabs()?;
    let chosen = tabs
        .iter()
        .find(|tab| {
            tab.active && resolve_fixture_browser(&tab.browser).is_some_and(|c| c.id == spec.id)
        })
        .or_else(|| {
            tabs.iter()
                .find(|tab| resolve_fixture_browser(&tab.browser).is_some_and(|c| c.id == spec.id))
        })?;
    to_active_tab(spec, chosen.clone())
}

pub(crate) fn read_active_tab_html(
    fixture: &BddFixtureRuntime,
    enabled: EnabledBrowsers,
    bundle_id: Option<&str>,
    app_name: Option<&str>,
) -> Option<ActiveTabPage> {
    let target_spec = if bundle_id.is_some() || app_name.is_some() {
        let spec = resolve_browser(bundle_id, app_name)?;
        if !enabled.allows(spec.id) {
            return None;
        }
        Some(spec)
    } else {
        None
    };

    if let Some(active) = fixture.active_browser_tab()
        && let Some(spec) = resolve_fixture_browser(&active.browser)
        && enabled.allows(spec.id)
        && target_spec.is_none_or(|wanted| wanted.id == spec.id)
        && let Some(page) = tab_html(&active)
    {
        return Some(page);
    }

    let tabs = fixture.browser_tabs()?;
    let chosen = tabs
        .iter()
        .find(|tab| {
            tab.active
                && resolve_fixture_browser(&tab.browser).is_some_and(|spec| {
                    enabled.allows(spec.id) && target_spec.is_none_or(|wanted| wanted.id == spec.id)
                })
        })
        .or_else(|| {
            tabs.iter().find(|tab| {
                resolve_fixture_browser(&tab.browser).is_some_and(|spec| {
                    enabled.allows(spec.id) && target_spec.is_none_or(|wanted| wanted.id == spec.id)
                })
            })
        })?;
    tab_html(chosen)
}

pub(crate) fn focus_tab(
    fixture: &BddFixtureRuntime,
    spec: &BrowserSpec,
    window_index: u32,
    tab_index: u32,
) -> anyhow::Result<()> {
    let target_id = spec.id;
    fixture.focus_browser_tab(window_index, tab_index, |raw| {
        resolve_fixture_browser(raw).is_some_and(|candidate| candidate.id == target_id)
    })
}

fn to_browser_tab(spec: &BrowserSpec, tab: FixtureBrowserTab) -> Option<BrowserTab> {
    let url = sanitize_listed_url(&tab.url)?.to_owned();
    Some(BrowserTab {
        browser_id: spec.id.to_owned(),
        browser_name: spec.name.to_owned(),
        bundle_id: spec.bundle_id.to_owned(),
        window_index: tab.window_id.max(1),
        tab_index: tab.tab_index.max(1),
        title: sanitize_tab_title(&tab.title),
        url,
        is_active: tab.active,
    })
}

fn to_active_tab(spec: &BrowserSpec, tab: FixtureBrowserTab) -> Option<ActiveBrowserTab> {
    let url = sanitize_page_url(&tab.url)?.to_owned();
    Some(ActiveBrowserTab {
        browser_id: spec.id.to_owned(),
        browser_name: spec.name.to_owned(),
        bundle_id: spec.bundle_id.to_owned(),
        title: sanitize_tab_title(&tab.title),
        url,
    })
}

fn tab_html(tab: &FixtureBrowserTab) -> Option<ActiveTabPage> {
    sanitize_page_url(&tab.url)?;
    let html = clamp_html_utf8(tab.html.as_deref()?.trim(), MAX_EXTRACTED_HTML_BYTES);
    if html.trim().is_empty() {
        return None;
    }
    Some(ActiveTabPage {
        title: sanitize_tab_title(&tab.title),
        html,
    })
}
