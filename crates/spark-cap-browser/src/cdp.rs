//! Chromium DevTools Protocol (CDP) HTTP JSON tab discovery (`http://127.0.0.1:9222/json/list`).
//!
//! Uses a strict 300ms socket connect/read budget over loopback `TcpStream` so closed browsers
//! or disabled remote debugging fail open to an empty list without stalling launcher queries.

#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use serde::Deserialize;
use spark_plugin_sdk::browser_config::{EnabledBrowsers, chromium_installs};

use crate::catalog::{
    ActiveBrowserTab, BROWSERS, BrowserEngine, BrowserSpec, BrowserTab, spec_by_id,
};
use crate::parse::usable_page_url;

pub(crate) const DEFAULT_CDP_PORT: u16 = 9222;
pub(crate) const CDP_TIMEOUT: Duration = Duration::from_millis(300);
const MAX_CDP_HTTP_BYTES: usize = 2 * 1024 * 1024;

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

/// Parses Chromium `/json/list` JSON array into 1-based [`BrowserTab`] entries.
pub(crate) fn parse_cdp_targets_json(json: &str, spec: &BrowserSpec) -> Vec<BrowserTab> {
    let Ok(targets) = serde_json::from_str::<Vec<CdpTarget>>(json) else {
        return Vec::new();
    };
    let mut tabs = Vec::new();
    for target in targets {
        let kind = target.target_type.trim();
        if !kind.is_empty() && !kind.eq_ignore_ascii_case("page") {
            continue;
        }
        let url = target.url.trim();
        if !usable_page_url(url) || is_internal_devtools_url(url) {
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
            title: target.title.trim_matches(['\r', '\n']).to_owned(),
            url: url.to_owned(),
            is_active,
        });
    }
    tabs
}

fn is_internal_devtools_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let scheme = lower.split_once(':').map(|(head, _)| head).unwrap_or("");
    scheme == "devtools" || scheme == "chrome-devtools"
}

/// Maps `/json/version` metadata (`Browser` / `User-Agent`) to a known Chromium [`BrowserSpec`].
pub(crate) fn detect_browser_from_version_json(version_json: Option<&str>) -> &'static BrowserSpec {
    let fallback = spec_by_id("chrome").unwrap_or(&BROWSERS[0]);
    let Some(raw) = version_json else {
        return fallback;
    };
    let Ok(ver) = serde_json::from_str::<CdpVersion>(raw) else {
        return fallback;
    };
    let combined = format!("{} {}", ver.browser, ver.user_agent).to_ascii_lowercase();
    if combined.contains("edg/") || combined.contains("microsoft edge") {
        spec_by_id("edge").unwrap_or(fallback)
    } else if combined.contains("brave") {
        spec_by_id("brave").unwrap_or(fallback)
    } else if combined.contains("vivaldi") {
        spec_by_id("vivaldi").unwrap_or(fallback)
    } else if combined.contains("arc/") || combined.starts_with("arc ") {
        spec_by_id("arc").unwrap_or(fallback)
    } else {
        fallback
    }
}

/// Parses line 1 of Chromium's `<user_data_dir>/DevToolsActivePort` file.
pub(crate) fn parse_devtools_active_port(contents: &str) -> Option<u16> {
    let line = contents.lines().next()?.trim();
    let port = line.parse::<u16>().ok()?;
    (port >= 1024).then_some(port)
}

pub(crate) fn any_chromium_enabled(enabled: EnabledBrowsers) -> bool {
    BROWSERS
        .iter()
        .any(|spec| spec.engine == BrowserEngine::Chromium && enabled.allows(spec.id))
}

/// Queries `http://127.0.0.1:9222/json/list` (plus any custom `DevToolsActivePort` installs)
/// within a bounded 300ms timeout.
pub(crate) fn list_cdp_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    if !any_chromium_enabled(enabled) {
        return Vec::new();
    }
    let mut tabs = Vec::new();
    let deadline = Instant::now() + CDP_TIMEOUT;

    if let Some(list_json) = http_get_loopback(DEFAULT_CDP_PORT, "/json/list", deadline) {
        let ver_json = http_get_loopback(DEFAULT_CDP_PORT, "/json/version", deadline);
        let owner = detect_browser_from_version_json(ver_json.as_deref());
        if enabled.allows(owner.id) {
            tabs.extend(parse_cdp_targets_json(&list_json, owner));
        }
    }

    for install in chromium_installs() {
        if !enabled.allows(install.id) {
            continue;
        }
        let port_file = install.user_data_dir.join("DevToolsActivePort");
        let Ok(raw) = std::fs::read_to_string(port_file) else {
            continue;
        };
        let Some(port) = parse_devtools_active_port(&raw) else {
            continue;
        };
        if port == DEFAULT_CDP_PORT {
            continue;
        }
        let Some(spec) = spec_by_id(install.id) else {
            continue;
        };
        let install_deadline = Instant::now() + CDP_TIMEOUT;
        if let Some(json) = http_get_loopback(port, "/json/list", install_deadline) {
            tabs.extend(parse_cdp_targets_json(&json, spec));
        }
    }
    tabs
}

pub(crate) fn list_cdp_tabs_for_spec(spec: BrowserSpec) -> Vec<BrowserTab> {
    if spec.engine != BrowserEngine::Chromium {
        return Vec::new();
    }
    let deadline = Instant::now() + CDP_TIMEOUT;
    if let Some(list_json) = http_get_loopback(DEFAULT_CDP_PORT, "/json/list", deadline) {
        let ver_json = http_get_loopback(DEFAULT_CDP_PORT, "/json/version", deadline);
        let owner = detect_browser_from_version_json(ver_json.as_deref());
        if owner.id == spec.id {
            return parse_cdp_targets_json(&list_json, owner);
        }
    }
    for install in chromium_installs() {
        if install.id != spec.id {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(install.user_data_dir.join("DevToolsActivePort"))
        else {
            continue;
        };
        let Some(port) = parse_devtools_active_port(&raw) else {
            continue;
        };
        if port != DEFAULT_CDP_PORT
            && let Some(json) = http_get_loopback(port, "/json/list", Instant::now() + CDP_TIMEOUT)
        {
            return parse_cdp_targets_json(&json, &spec);
        }
    }
    Vec::new()
}

pub(crate) fn probe_active_tab(spec: BrowserSpec) -> Option<ActiveBrowserTab> {
    if spec.engine != BrowserEngine::Chromium {
        return None;
    }
    let deadline = Instant::now() + CDP_TIMEOUT;
    let list_json = http_get_loopback(DEFAULT_CDP_PORT, "/json/list", deadline)?;
    let ver_json = http_get_loopback(DEFAULT_CDP_PORT, "/json/version", deadline);
    let owner = detect_browser_from_version_json(ver_json.as_deref());
    if owner.id != spec.id {
        return None;
    }
    let first = parse_cdp_targets_json(&list_json, owner)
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

pub(crate) fn http_get_loopback(port: u16, path: &str, deadline: Instant) -> Option<String> {
    let remaining = deadline.checked_duration_since(Instant::now())?;
    if remaining.is_zero() {
        return None;
    }
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, remaining).ok()?;
    let _ = stream.set_nodelay(true);

    let write_rem = deadline.checked_duration_since(Instant::now())?;
    stream.set_write_timeout(Some(write_rem)).ok()?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).ok()?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if raw.len() >= MAX_CDP_HTTP_BYTES {
            return None;
        }
        let read_rem = deadline.checked_duration_since(Instant::now())?;
        if read_rem.is_zero() {
            return None;
        }
        stream.set_read_timeout(Some(read_rem)).ok()?;
        let room = (MAX_CDP_HTTP_BYTES - raw.len()).min(chunk.len());
        match stream.read(&mut chunk[..room]) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    extract_http_200_body(&raw)
}

pub(crate) fn extract_http_200_body(response: &[u8]) -> Option<String> {
    let (header_bytes, body_bytes) = split_http_headers(response)?;
    let headers = std::str::from_utf8(header_bytes).ok()?;
    let mut lines = headers.lines();
    let status_line = lines.next()?.trim();
    let status_code = status_line.split_whitespace().nth(1)?;
    if status_code != "200" {
        return None;
    }
    let mut is_chunked = false;
    let mut content_len: Option<usize> = None;
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if name.trim().eq_ignore_ascii_case("content-length") {
                content_len = val.trim().parse::<usize>().ok();
            }
        }
    }
    let decoded = if is_chunked {
        decode_chunked_body(body_bytes)?
    } else if let Some(len) = content_len {
        if body_bytes.len() < len {
            return None;
        }
        body_bytes[..len].to_vec()
    } else {
        body_bytes.to_vec()
    };
    String::from_utf8(decoded).ok()
}

fn split_http_headers(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    if let Some(idx) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        Some((&raw[..idx], &raw[idx + 4..]))
    } else if let Some(idx) = raw.windows(2).position(|w| w == b"\n\n") {
        Some((&raw[..idx], &raw[idx + 2..]))
    } else {
        None
    }
}

fn decode_chunked_body(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size_token = std::str::from_utf8(&rest[..line_end])
            .ok()?
            .split(';')
            .next()?
            .trim();
        let chunk_size = usize::from_str_radix(size_token, 16).ok()?;
        rest = &rest[line_end + 2..];
        if chunk_size == 0 {
            break;
        }
        if rest.len() < chunk_size + 2 || out.len().saturating_add(chunk_size) > MAX_CDP_HTTP_BYTES
        {
            return None;
        }
        out.extend_from_slice(&rest[..chunk_size]);
        if &rest[chunk_size..chunk_size + 2] != b"\r\n" {
            return None;
        }
        rest = &rest[chunk_size + 2..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cdp_page_targets_filters_workers_and_detects_browsers() {
        let sample = r#"[
            {"id":"1","type":"service_worker","title":"SW","url":"https://example.com"},
            {"id":"2","type":"page","title":"Blank","url":"about:blank"},
            {"id":"3","type":"page","title":"Rust Docs\n","url":"https://doc.rust-lang.org"},
            {"id":"4","type":"page","title":"Crates.io — 中文","url":"https://crates.io"},
            {"id":"5","type":"iframe","title":"Frame","url":"https://docs.rs/tokio"}
        ]"#;
        let edge_spec = detect_browser_from_version_json(Some(
            r#"{"Browser":"Edg/131.0.2903.70","Protocol-Version":"1.3"}"#,
        ));
        assert_eq!(edge_spec.id, "edge");
        assert_eq!(
            detect_browser_from_version_json(Some(r#"{"Browser":"Brave/1.73.91"}"#)).id,
            "brave"
        );
        assert_eq!(
            detect_browser_from_version_json(Some(r#"{"Browser":"Vivaldi/7.0"}"#)).id,
            "vivaldi"
        );
        assert_eq!(
            detect_browser_from_version_json(Some(r#"{"Browser":"Chrome/131.0.0.0"}"#)).id,
            "chrome"
        );
        assert_eq!(detect_browser_from_version_json(None).id, "chrome");

        let tabs = parse_cdp_targets_json(sample, edge_spec);
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].browser_id, "edge");
        assert_eq!(tabs[0].bundle_id, "com.microsoft.edgemac");
        assert_eq!(tabs[0].window_index, 1);
        assert_eq!(tabs[0].tab_index, 1);
        assert!(tabs[0].is_active);
        assert_eq!(tabs[0].title, "Rust Docs");
        assert_eq!(tabs[0].url, "https://doc.rust-lang.org");
        assert_eq!(tabs[1].tab_index, 2);
        assert!(!tabs[1].is_active);
        assert_eq!(tabs[1].title, "Crates.io — 中文");
        assert_eq!(tabs[1].url, "https://crates.io");
        assert!(parse_cdp_targets_json("not-json", edge_spec).is_empty());
    }

    #[test]
    fn decodes_http_200_content_length_chunked_and_active_port_files() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n[]trailing";
        assert_eq!(extract_http_200_body(plain).as_deref(), Some("[]"));

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n[{\"t\r\n9\r\nitle\":1}]\r\n0\r\n\r\n";
        assert_eq!(
            extract_http_200_body(chunked).as_deref(),
            Some("[{\"title\":1}]")
        );
        let bad_chunk = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n[{\"t\r\n8\r\nitle\":1}]\r\n0\r\n\r\n";
        assert!(extract_http_200_body(bad_chunk).is_none());

        let err_404 = b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\n[]";
        assert!(extract_http_200_body(err_404).is_none());

        assert_eq!(
            parse_devtools_active_port("9333\n/devtools/browser/abc\n"),
            Some(9333)
        );
        assert!(parse_devtools_active_port("80\n/bad").is_none());
        assert!(parse_devtools_active_port("invalid").is_none());
    }
}
