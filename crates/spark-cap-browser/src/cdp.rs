//! Chromium DevTools Protocol (CDP) HTTP JSON tab discovery (`http://127.0.0.1:9222/json/list`).
//!
//! Uses a strict 300ms socket connect/read budget over loopback `TcpStream` so closed browsers
//! or disabled remote debugging fail open to an empty list without stalling launcher queries.

#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use serde::Deserialize;
use spark_plugin_sdk::browser_config::{ChromiumInstall, EnabledBrowsers, chromium_installs};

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
pub(crate) fn parse_cdp_targets_json(json: &str, spec: &BrowserSpec) -> Vec<BrowserTab> {
    let Ok(targets) = serde_json::from_str::<Vec<CdpTarget>>(json) else {
        return Vec::new();
    };
    let mut tabs = Vec::new();
    for t in targets {
        let (kind, url) = (t.target_type.trim(), t.url.trim());
        if (!kind.is_empty() && !kind.eq_ignore_ascii_case("page"))
            || !usable_page_url(url)
            || is_internal_devtools_url(url)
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
            title: t.title.trim_matches(['\r', '\n']).to_owned(),
            url: url.to_owned(),
            is_active,
        });
    }
    tabs
}
fn is_internal_devtools_url(url: &str) -> bool {
    matches!(
        url.split_once(':')
            .map(|(s, _)| s.to_ascii_lowercase())
            .as_deref(),
        Some("devtools" | "chrome-devtools")
    )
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

fn query_port_tabs(port: u16) -> Option<(&'static BrowserSpec, Vec<BrowserTab>)> {
    let deadline = Instant::now() + CDP_TIMEOUT;
    let list_json = http_get_loopback(port, "/json/list", deadline)?;
    let ver_json = http_get_loopback(port, "/json/version", deadline);
    let owner = detect_browser_from_version_json(ver_json.as_deref());
    Some((owner, parse_cdp_targets_json(&list_json, owner)))
}

fn read_install_cdp_tabs(install: &ChromiumInstall, skip_port: u16) -> Option<Vec<BrowserTab>> {
    let raw = std::fs::read_to_string(install.user_data_dir.join("DevToolsActivePort")).ok()?;
    let port = parse_devtools_active_port(&raw).filter(|p| *p != skip_port)?;
    let spec = spec_by_id(install.id)?;
    let json = http_get_loopback(port, "/json/list", Instant::now() + CDP_TIMEOUT)?;
    Some(parse_cdp_targets_json(&json, spec))
}

/// Queries `http://127.0.0.1:9222/json/list` (plus any custom `DevToolsActivePort` installs)
/// within a bounded 300ms timeout.
pub(crate) fn list_cdp_tabs(enabled: EnabledBrowsers) -> Vec<BrowserTab> {
    if !any_chromium_enabled(enabled) {
        return Vec::new();
    }
    let mut tabs = Vec::new();
    if let Some((owner, found)) = query_port_tabs(DEFAULT_CDP_PORT)
        && enabled.allows(owner.id)
    {
        tabs.extend(found);
    }
    for install in chromium_installs() {
        if enabled.allows(install.id)
            && let Some(found) = read_install_cdp_tabs(&install, DEFAULT_CDP_PORT)
        {
            tabs.extend(found);
        }
    }
    tabs
}

pub(crate) fn list_cdp_tabs_for_spec_with(
    spec: BrowserSpec,
    default_port: u16,
    installs: &[ChromiumInstall],
) -> Vec<BrowserTab> {
    if spec.engine != BrowserEngine::Chromium {
        return Vec::new();
    }
    if let Some((owner, found)) = query_port_tabs(default_port)
        && owner.id == spec.id
    {
        return found;
    }
    installs
        .iter()
        .filter(|install| install.id == spec.id)
        .find_map(|install| read_install_cdp_tabs(install, default_port))
        .unwrap_or_default()
}

pub(crate) fn list_cdp_tabs_for_spec(spec: BrowserSpec) -> Vec<BrowserTab> {
    list_cdp_tabs_for_spec_with(spec, DEFAULT_CDP_PORT, &chromium_installs())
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
    probe_active_tab_with(spec, DEFAULT_CDP_PORT, &chromium_installs())
}

pub(crate) fn http_get_loopback(port: u16, path: &str, deadline: Instant) -> Option<String> {
    let rem = deadline
        .checked_duration_since(Instant::now())
        .filter(|d| !d.is_zero())?;
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, rem).ok()?;
    let _ = stream.set_nodelay(true);
    stream
        .set_write_timeout(Some(deadline.checked_duration_since(Instant::now())?))
        .ok()?;
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let mut chunk = [0u8; 8192];
    while raw.len() < MAX_CDP_HTTP_BYTES {
        let read_rem = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())?;
        stream.set_read_timeout(Some(read_rem)).ok()?;
        let room = (MAX_CDP_HTTP_BYTES - raw.len()).min(chunk.len());
        match stream.read(&mut chunk[..room]) {
            Ok(0) => return extract_http_200_body(&raw),
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    None
}

pub(crate) fn extract_http_200_body(response: &[u8]) -> Option<String> {
    let (header_bytes, body_bytes) = split_http_headers(response)?;
    let mut lines = std::str::from_utf8(header_bytes).ok()?.lines();
    if lines.next()?.split_whitespace().nth(1) != Some("200") {
        return None;
    }
    let (mut is_chunked, mut content_len) = (false, None);
    for (name, val) in lines.filter_map(|line| line.split_once(':')) {
        if name.trim().eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            is_chunked = true;
        } else if name.trim().eq_ignore_ascii_case("content-length") {
            content_len = val.trim().parse::<usize>().ok();
        }
    }
    let decoded = match (is_chunked, content_len) {
        (true, _) => decode_chunked_body(body_bytes)?,
        (false, Some(len)) => body_bytes.get(..len)?.to_vec(),
        (false, None) => body_bytes.to_vec(),
    };
    String::from_utf8(decoded).ok()
}

fn split_http_headers(raw: &[u8]) -> Option<(&[u8], &[u8])> {
    raw.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (&raw[..i], &raw[i + 4..]))
        .or_else(|| {
            raw.windows(2)
                .position(|w| w == b"\n\n")
                .map(|i| (&raw[..i], &raw[i + 2..]))
        })
}

fn decode_chunked_body(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = rest.windows(2).position(|w| w == b"\r\n")?;
        let token = std::str::from_utf8(&rest[..end])
            .ok()?
            .split(';')
            .next()?
            .trim();
        let size = usize::from_str_radix(token, 16).ok()?;
        rest = &rest[end + 2..];
        if size == 0 {
            return Some(out);
        }
        if rest.len() < size + 2
            || out.len().saturating_add(size) > MAX_CDP_HTTP_BYTES
            || &rest[size..size + 2] != b"\r\n"
        {
            return None;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Join = std::thread::JoinHandle<()>;

    fn serve_cdp(routes: &[(&'static str, &'static str)], n: usize) -> (u16, Join) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let (port, table) = (l.local_addr().expect("addr").port(), routes.to_vec());
        let h = std::thread::spawn(move || {
            for _ in 0..n {
                let (mut s, _) = l.accept().expect("accept");
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let (mut req, mut buf) = (Vec::new(), [0u8; 512]);
                while let Ok(k) = s.read(&mut buf) {
                    req.extend_from_slice(&buf[..k]);
                    if k == 0 || req.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&req);
                let path = text.split_whitespace().nth(1).unwrap_or("/");
                let body = table
                    .iter()
                    .find(|(k, _)| *k == path)
                    .map_or("[]", |(_, v)| *v);
                let msg = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(msg.as_bytes());
                let _ = s.flush();
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
        });
        (port, h)
    }

    #[test]
    fn parses_cdp_page_targets_filters_workers_and_detects_browsers() {
        let sample = concat!(
            r#"[{"id":"1","type":"service_worker","title":"SW","url":"https://example.com"},"#,
            r#"{"id":"2","type":"page","title":"Blank","url":"about:blank"},"#,
            r#"{"id":"3","type":"page","title":"Rust Docs\n","url":"https://doc.rust-lang.org"},"#,
            r#"{"id":"4","type":"page","title":"Crates.io — 中文","url":"https://crates.io"},"#,
            r#"{"id":"5","type":"iframe","title":"Frame","url":"https://docs.rs/tokio"}]"#,
        );
        let edge = detect_browser_from_version_json(Some(r#"{"Browser":"Edg/131.0.2903.70"}"#));
        assert_eq!(edge.id, "edge");
        for (raw, want) in [
            (Some(r#"{"Browser":"Brave/1.73.91"}"#), "brave"),
            (Some(r#"{"Browser":"Vivaldi/7.0"}"#), "vivaldi"),
            (Some(r#"{"Browser":"Chrome/131.0.0.0"}"#), "chrome"),
            (None, "chrome"),
        ] {
            assert_eq!(detect_browser_from_version_json(raw).id, want);
        }
        let tabs = parse_cdp_targets_json(sample, edge);
        assert_eq!(tabs.len(), 2);
        assert!(tabs[0].browser_id == "edge" && tabs[0].bundle_id == "com.microsoft.edgemac");
        assert!(tabs[0].is_active && tabs[0].window_index == 1 && tabs[0].tab_index == 1);
        assert!(tabs[0].title == "Rust Docs" && tabs[0].url == "https://doc.rust-lang.org");
        assert_eq!((tabs[1].is_active, tabs[1].tab_index), (false, 2));
        assert_eq!(tabs[1].title, "Crates.io — 中文");
        assert!(parse_cdp_targets_json("not-json", edge).is_empty());
    }

    #[test]
    fn decodes_http_200_and_probes_custom_devtools_active_port() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n[]trailing";
        assert_eq!(extract_http_200_body(ok).as_deref(), Some("[]"));
        let ch = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n[{\"t\r\n9\r\nitle\":1}]\r\n0\r\n\r\n";
        assert_eq!(extract_http_200_body(ch), Some("[{\"title\":1}]".into()));
        let bad = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n[{\"t\r\n8\r\nitle\":1}]\r\n0\r\n\r\n";
        assert!(extract_http_200_body(bad).is_none());
        assert!(extract_http_200_body(b"HTTP/1.1 404 Not Found\r\n\r\n[]").is_none());
        assert_eq!(parse_devtools_active_port("9333\n/ws\n"), Some(9333));
        assert!(parse_devtools_active_port("80\n/bad").is_none());

        let mk_edge = |port: u16| {
            let d = tempfile::tempdir().unwrap();
            std::fs::write(d.path().join("DevToolsActivePort"), format!("{port}\n")).unwrap();
            let user_data_dir = d.path().into();
            (
                d,
                ChromiumInstall {
                    id: "edge",
                    name: "Edge",
                    user_data_dir,
                },
            )
        };
        let c_tabs = r#"[{"type":"page","title":"Chrome","url":"https://c.example"}]"#;
        let e_tabs = r#"[{"type":"page","title":"Edge Active","url":"https://spark.draki.dev"}]"#;
        let c_ver = r#"{"Browser":"Chrome/131"}"#;
        let (dp, ds) = serve_cdp(&[("/json/list", c_tabs), ("/json/version", c_ver)], 2);
        let (ep, es) = serve_cdp(&[("/json/list", e_tabs)], 1);
        let ((_d1, dup), (_d2, edge_inst)) = (mk_edge(dp), mk_edge(ep));
        let insts = [dup, edge_inst];
        assert!(probe_active_tab_with(*spec_by_id("firefox").unwrap(), dp, &insts).is_none());
        let got = probe_active_tab_with(*spec_by_id("edge").unwrap(), dp, &insts).unwrap();
        let _ = (ds.join().unwrap(), es.join().unwrap());
        assert_eq!(got.browser_id, "edge");
        assert_eq!(got.browser_name, "Edge");
        assert_eq!(got.bundle_id, "com.microsoft.edgemac");
        assert_eq!(got.title, "Edge Active");
        assert_eq!(got.url, "https://spark.draki.dev");
    }
}
