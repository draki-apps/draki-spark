//! Chromium DevTools Protocol (CDP) HTTP JSON tab discovery (`127.0.0.1:9222/json/list`).
//!
//! Probes candidate ports concurrently within a single bounded 300ms deadline over loopback
//! `TcpStream` so closed browsers or hung local services never stall launcher queries.

#![cfg_attr(target_os = "macos", allow(dead_code))]

mod http;
#[cfg(test)]
mod test_transport;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::Instant;

use serde::Deserialize;
use spark_plugin_sdk::browser_config::{ChromiumInstall, EnabledBrowsers, chromium_installs};

use crate::catalog::{
    ActiveBrowserTab, BROWSERS, BrowserEngine, BrowserSpec, BrowserTab, spec_by_id,
};
use crate::fs_guard::{is_real_dir, read_regular_file_capped};
use crate::parse::{MAX_OPEN_TABS_PER_BROWSER, sanitize_page_url, sanitize_tab_title};
use crate::profiles::{HostPlatform, chromium_installs_in, host_home_dir};

pub(crate) use http::{CDP_TIMEOUT, http_get_loopback};

pub(crate) const DEFAULT_CDP_PORT: u16 = 9222;
const MAX_PORT_FILE_BYTES: u64 = 256;
const MAX_CDP_PORT_PROBES: usize = 12;

#[derive(Debug, Deserialize)]
struct CdpTarget {
    #[serde(default, rename = "type")]
    target_type: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    url: String,
}

#[derive(Debug, Deserialize)]
struct CdpVersion {
    #[serde(default, rename = "Browser")]
    browser: String,
    #[serde(default, rename = "User-Agent")]
    user_agent: String,
}

pub(crate) fn parse_cdp_targets_json(json: &str, spec: &BrowserSpec) -> Vec<BrowserTab> {
    let Ok(targets) = serde_json::from_str::<Vec<CdpTarget>>(json) else {
        return Vec::new();
    };
    let mut tabs = Vec::new();
    for t in targets {
        if tabs.len() >= MAX_OPEN_TABS_PER_BROWSER {
            break;
        }
        let kind = t.target_type.trim();
        let Some(url) = sanitize_page_url(&t.url) else {
            continue;
        };
        if (!kind.is_empty() && !kind.eq_ignore_ascii_case("page")) || is_internal_devtools_url(url)
        {
            continue;
        }
        let tab_index = u32::try_from(tabs.len() + 1).unwrap_or(u32::MAX);
        let is_active = tabs.is_empty();
        tabs.push(BrowserTab {
            browser_id: spec.id.to_owned(),
            browser_name: spec.name.to_owned(),
            bundle_id: spec.bundle_id.to_owned(),
            window_index: 1,
            tab_index,
            title: sanitize_tab_title(&t.title),
            url: url.to_owned(),
            is_active,
        });
    }
    tabs
}

fn is_internal_devtools_url(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("devtools") || scheme.eq_ignore_ascii_case("chrome-devtools")
}

/// Maps `/json/version` metadata (`Browser` / `User-Agent`) to a known Chromium [`BrowserSpec`].
pub(crate) fn detect_browser_from_version_json(version_json: Option<&str>) -> &'static BrowserSpec {
    let fallback = spec_by_id("chrome").unwrap_or(&BROWSERS[0]);
    let Some(ver) = version_json.and_then(|raw| serde_json::from_str::<CdpVersion>(raw).ok())
    else {
        return fallback;
    };
    let combined = format!("{} {}", ver.browser, ver.user_agent).to_ascii_lowercase();
    let id = if combined.contains("edg/") || combined.contains("microsoft edge") {
        "edge"
    } else if combined.contains("brave") {
        "brave"
    } else if combined.contains("vivaldi") {
        "vivaldi"
    } else if combined.contains("arc/") || combined.starts_with("arc ") {
        "arc"
    } else {
        return fallback;
    };
    spec_by_id(id).unwrap_or(fallback)
}

/// Parses line 1 of Chromium's `<user_data_dir>/DevToolsActivePort` file.
pub(crate) fn parse_devtools_active_port(contents: &str) -> Option<u16> {
    contents
        .lines()
        .next()?
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|port| *port >= 1024)
}

pub(crate) fn any_chromium_enabled(enabled: EnabledBrowsers) -> bool {
    BROWSERS
        .iter()
        .any(|spec| spec.engine == BrowserEngine::Chromium && enabled.allows(spec.id))
}

pub(crate) fn read_devtools_port_file(user_data_dir: &Path) -> Option<u16> {
    if !is_real_dir(user_data_dir) {
        return None;
    }
    let path = user_data_dir.join("DevToolsActivePort");
    let (bytes, _) = read_regular_file_capped(&path, MAX_PORT_FILE_BYTES).ok()?;
    parse_devtools_active_port(&String::from_utf8_lossy(&bytes))
}

fn discover_all_chromium_installs() -> Vec<ChromiumInstall> {
    let mut installs = chromium_installs();
    installs.retain(|i| is_real_dir(&i.user_data_dir));
    if let Some(home) = host_home_dir() {
        for extra in chromium_installs_in(&home, HostPlatform::current()) {
            if !installs
                .iter()
                .any(|existing| existing.user_data_dir == extra.user_data_dir)
            {
                installs.push(extra);
            }
        }
    }
    installs
}

fn query_default_port(
    port: u16,
    deadline: Instant,
) -> Option<(&'static BrowserSpec, Vec<BrowserTab>)> {
    let list_json = http_get_loopback(port, "/json/list", deadline)?;
    let ver_json = http_get_loopback(port, "/json/version", deadline);
    let owner = detect_browser_from_version_json(ver_json.as_deref());
    Some((owner, parse_cdp_targets_json(&list_json, owner)))
}

fn query_known_spec_port(
    port: u16,
    spec: &'static BrowserSpec,
    deadline: Instant,
) -> Option<Vec<BrowserTab>> {
    let json = http_get_loopback(port, "/json/list", deadline)?;
    Some(parse_cdp_targets_json(&json, spec))
}

fn collect_unique_install_ports(
    installs: &[ChromiumInstall],
    default_port: u16,
    mut include: impl FnMut(&ChromiumInstall) -> bool,
) -> Vec<(u16, &'static BrowserSpec)> {
    let mut seen = vec![default_port];
    let mut targets = Vec::new();
    for install in installs {
        if targets.len() >= MAX_CDP_PORT_PROBES {
            break;
        }
        if !include(install) {
            continue;
        }
        let Some(spec) = spec_by_id(install.id) else {
            continue;
        };
        let Some(port) = read_devtools_port_file(&install.user_data_dir) else {
            continue;
        };
        if !seen.contains(&port) {
            seen.push(port);
            targets.push((port, spec));
        }
    }
    targets
}

pub(crate) fn list_cdp_tabs_with(
    enabled: EnabledBrowsers,
    default_port: u16,
    installs: &[ChromiumInstall],
) -> Vec<BrowserTab> {
    if !any_chromium_enabled(enabled) {
        return Vec::new();
    }
    let extra = collect_unique_install_ports(installs, default_port, |i| enabled.allows(i.id));
    let deadline = Instant::now() + CDP_TIMEOUT;
    if extra.is_empty() {
        return query_default_port(default_port, deadline)
            .filter(|(owner, _)| enabled.allows(owner.id))
            .map_or_else(Vec::new, |(_, tabs)| tabs);
    }
    let (default_res, extra_res) = std::thread::scope(|scope| {
        let def_handle = scope.spawn(move || query_default_port(default_port, deadline));
        let handles: Vec<_> = extra
            .into_iter()
            .map(|(port, spec)| scope.spawn(move || query_known_spec_port(port, spec, deadline)))
            .collect();
        let def = def_handle.join().ok().flatten();
        let rest: Vec<_> = handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect();
        (def, rest)
    });
    let mut tabs = Vec::new();
    if let Some((owner, found)) = default_res
        && enabled.allows(owner.id)
    {
        tabs.extend(found);
    }
    for found in extra_res {
        tabs.extend(found);
    }
    tabs
}

/// Queries `127.0.0.1:9222/json/list` plus custom `DevToolsActivePort` installs
/// concurrently within a single bounded 300ms timeout.
pub(crate) fn list_cdp_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    list_cdp_tabs_with(enabled, DEFAULT_CDP_PORT, &discover_all_chromium_installs())
}

pub(crate) fn list_cdp_tabs_for_spec_with(
    spec: BrowserSpec,
    default_port: u16,
    installs: &[ChromiumInstall],
) -> Vec<BrowserTab> {
    if spec.engine != BrowserEngine::Chromium {
        return Vec::new();
    }
    let extra = collect_unique_install_ports(installs, default_port, |i| i.id == spec.id);
    let deadline = Instant::now() + CDP_TIMEOUT;
    if extra.is_empty() {
        return query_default_port(default_port, deadline)
            .filter(|(owner, _)| owner.id == spec.id)
            .map_or_else(Vec::new, |(_, tabs)| tabs);
    }
    let (default_res, extra_res) = std::thread::scope(|scope| {
        let def_handle = scope.spawn(move || query_default_port(default_port, deadline));
        let handles: Vec<_> = extra
            .into_iter()
            .map(|(port, s)| scope.spawn(move || query_known_spec_port(port, s, deadline)))
            .collect();
        let def = def_handle.join().ok().flatten();
        let rest: Vec<_> = handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect();
        (def, rest)
    });
    if let Some((owner, found)) = default_res
        && owner.id == spec.id
    {
        return found;
    }
    extra_res.into_iter().next().unwrap_or_default()
}

pub(crate) fn list_cdp_tabs_for_spec(spec: BrowserSpec) -> Vec<BrowserTab> {
    list_cdp_tabs_for_spec_with(spec, DEFAULT_CDP_PORT, &discover_all_chromium_installs())
}

pub(crate) fn probe_active_tab_with(
    spec: BrowserSpec,
    default_port: u16,
    installs: &[ChromiumInstall],
) -> Option<ActiveBrowserTab> {
    let first = list_cdp_tabs_for_spec_with(spec, default_port, installs)
        .into_iter()
        .next()?;
    Some(ActiveBrowserTab {
        browser_id: first.browser_id,
        browser_name: first.browser_name,
        bundle_id: first.bundle_id,
        title: first.title,
        url: first.url,
    })
}

pub(crate) fn probe_active_tab(spec: BrowserSpec) -> Option<ActiveBrowserTab> {
    probe_active_tab_with(spec, DEFAULT_CDP_PORT, &discover_all_chromium_installs())
}
