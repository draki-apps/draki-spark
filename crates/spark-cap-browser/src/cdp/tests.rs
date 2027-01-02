use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

use spark_plugin_sdk::browser_config::{BrowserSourceStore, ChromiumInstall};

use super::http::extract_http_200_body;
use super::test_transport::MemListener;
use super::*;

type Join = std::thread::JoinHandle<()>;

fn handle_cdp_conn(mut s: impl Read + Write, table: &[(&'static str, &'static str)]) {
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
}

fn serve_cdp(routes: &[(&'static str, &'static str)], n: usize) -> (u16, Join) {
    let table = routes.to_vec();
    match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => {
            let port = l.local_addr().expect("addr").port();
            let h = std::thread::spawn(move || {
                for _ in 0..n {
                    let (s, _) = l.accept().expect("accept");
                    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                    handle_cdp_conn(&s, &table);
                    let _ = s.shutdown(std::net::Shutdown::Write);
                }
            });
            (port, h)
        }
        Err(err) if err.kind() == ErrorKind::PermissionDenied => {
            let l = MemListener::bind();
            let port = l.port;
            let h = std::thread::spawn(move || {
                for _ in 0..n {
                    let Some(mut s) = l.accept() else {
                        break;
                    };
                    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                    handle_cdp_conn(&mut s, &table);
                    s.shutdown_write();
                }
            });
            (port, h)
        }
        Err(err) => panic!("bind loopback: {err:?}"),
    }
}

struct RawServer {
    release: Option<SyncSender<()>>,
    handle: Option<Join>,
}

impl RawServer {
    fn finish(mut self) {
        self.release.take();
        if let Some(h) = self.handle.take() {
            h.join().expect("raw server thread panicked");
        }
    }
}

impl Drop for RawServer {
    fn drop(&mut self) {
        self.release.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn serve_raw_held(payload: Vec<u8>) -> (u16, RawServer) {
    let (tx, rx) = sync_channel::<()>(1);
    match TcpListener::bind("127.0.0.1:0") {
        Ok(l) => {
            let port = l.local_addr().expect("addr").port();
            let h = std::thread::spawn(move || {
                if let Ok((mut s, _)) = l.accept() {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut req = [0u8; 256];
                    let _ = s.read(&mut req);
                    if !payload.is_empty() {
                        let _ = s.write_all(&payload);
                        let _ = s.flush();
                    }
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
            });
            (
                port,
                RawServer {
                    release: Some(tx),
                    handle: Some(h),
                },
            )
        }
        Err(err) if err.kind() == ErrorKind::PermissionDenied => {
            let l = MemListener::bind();
            let port = l.port;
            let h = std::thread::spawn(move || {
                if let Some(mut s) = l.accept() {
                    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
                    let mut req = [0u8; 256];
                    let _ = s.read(&mut req);
                    if !payload.is_empty() {
                        let _ = s.write_all(&payload);
                        let _ = s.flush();
                    }
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
            });
            (
                port,
                RawServer {
                    release: Some(tx),
                    handle: Some(h),
                },
            )
        }
        Err(err) => panic!("bind raw loopback: {err:?}"),
    }
}

fn make_install(
    id: &'static str,
    name: &'static str,
    port: u16,
) -> (tempfile::TempDir, ChromiumInstall) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("DevToolsActivePort"),
        format!("{port}\n/devtools/browser\n"),
    )
    .expect("write port file");
    let user_data_dir = dir.path().to_path_buf();
    (
        dir,
        ChromiumInstall {
            id,
            name,
            user_data_dir,
        },
    )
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
        (Some(r#"{"Browser":"Arc/1.71.0"}"#), "arc"),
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
    assert_eq!(parse_devtools_active_port("1024\n/ws\n"), Some(1024));
    assert!(parse_devtools_active_port("1023\n/low").is_none());
    assert!(parse_devtools_active_port("65536\n/overflow").is_none());

    let c_tabs = r#"[{"type":"page","title":"Chrome","url":"https://c.example"}]"#;
    let e_tabs = r#"[{"type":"page","title":"Edge Active","url":"https://spark.draki.dev"}]"#;
    let c_ver = r#"{"Browser":"Chrome/131"}"#;
    let (dp, ds) = serve_cdp(&[("/json/list", c_tabs), ("/json/version", c_ver)], 2);
    let (ep, es) = serve_cdp(&[("/json/list", e_tabs)], 1);
    let ((_d1, dup), (_d2, edge_inst)) = (
        make_install("edge", "Edge", dp),
        make_install("edge", "Edge", ep),
    );
    let insts = [dup, edge_inst];
    assert!(probe_active_tab_with(*spec_by_id("firefox").unwrap(), dp, &insts).is_none());
    let got = probe_active_tab_with(*spec_by_id("edge").unwrap(), dp, &insts).unwrap();
    ds.join().unwrap();
    es.join().unwrap();
    assert_eq!(got.browser_id, "edge");
    assert_eq!(got.browser_name, "Edge");
    assert_eq!(got.bundle_id, "com.microsoft.edgemac");
    assert_eq!(got.title, "Edge Active");
    assert_eq!(got.url, "https://spark.draki.dev");
}

#[test]
fn http_loopback_completes_immediately_on_keep_alive_and_fast_fails_bad_banners() {
    // Server holds socket open until `finish()` so waiting for EOF would hit the 3s deadline.
    let body = r#"[{"type":"page","title":"Fast","url":"https://fast.example"}]"#;
    let keep_alive = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
        body.len()
    );
    let (ka_port, ka_srv) = serve_raw_held(keep_alive.into_bytes());
    let start = Instant::now();
    let res = http_get_loopback(ka_port, "/json/list", start + Duration::from_secs(3));
    assert_eq!(res.as_deref(), Some(body));
    assert!(start.elapsed() < Duration::from_secs(1));
    ka_srv.finish();

    // Oversized Content-Length fast-fails immediately without reading or waiting for 3s deadline.
    let huge_hdr = b"HTTP/1.1 200 OK\r\nContent-Length: 99999999\r\n\r\n[]".to_vec();
    let (huge_port, huge_srv) = serve_raw_held(huge_hdr);
    let huge_start = Instant::now();
    assert!(
        http_get_loopback(huge_port, "/json/list", huge_start + Duration::from_secs(3)).is_none()
    );
    assert!(huge_start.elapsed() < Duration::from_secs(1));
    huge_srv.finish();

    // Non-HTTP banner on reused port fast-fails immediately instead of waiting for 3s deadline.
    let (ssh_port, ssh_srv) = serve_raw_held(b"SSH-2.0-OpenSSH_9.6\r\n".to_vec());
    let ssh_start = Instant::now();
    assert!(
        http_get_loopback(ssh_port, "/json/list", ssh_start + Duration::from_secs(3)).is_none()
    );
    assert!(ssh_start.elapsed() < Duration::from_secs(1));
    ssh_srv.finish();
}

#[test]
fn parallel_port_probing_bounds_total_latency_and_honors_enabled_filter() {
    let (hung_default, s1) = serve_raw_held(Vec::new());
    let (hung_chrome, s2) = serve_raw_held(Vec::new());
    let (hung_edge, s3) = serve_raw_held(Vec::new());
    let brave_tabs = r#"[{"type":"page","title":"Brave Live","url":"https://brave.com"}]"#;
    let (brave_port, hb) = serve_cdp(&[("/json/list", brave_tabs)], 1);
    let (vivaldi_port, hv) = serve_cdp(&[], 0);

    let (_d1, i_chrome) = make_install("chrome", "Chrome", hung_chrome);
    let (_d2, i_edge) = make_install("edge", "Edge", hung_edge);
    let (_d3, i_brave) = make_install("brave", "Brave", brave_port);
    let (_d4, i_dup) = make_install("brave", "Brave", brave_port);
    let (_d5, i_vivaldi) = make_install("vivaldi", "Vivaldi", vivaldi_port);

    let store_dir = tempfile::tempdir().expect("store dir");
    let store = BrowserSourceStore::new(store_dir.path());
    store
        .set_enabled("vivaldi", false)
        .expect("disable vivaldi");

    let started = Instant::now();
    let tabs = list_cdp_tabs_with(
        store.snapshot(),
        hung_default,
        &[i_chrome, i_edge, i_brave, i_dup, i_vivaldi],
    );
    let elapsed = started.elapsed();

    assert!(
        elapsed < Duration::from_millis(750),
        "parallel probe took too long: {elapsed:?}"
    );
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].browser_id, "brave");
    assert_eq!(tabs[0].title, "Brave Live");

    s1.finish();
    s2.finish();
    s3.finish();
    hb.join().expect("brave server");
    hv.join()
        .expect("disabled vivaldi server must receive 0 requests");
}

#[test]
fn sanitizes_non_utf8_payloads_control_chars_devtools_and_dangerous_url_schemes() {
    let raw_resp = b"HTTP/1.1 200 OK\r\n\r\n[{\"type\":\"page\",\"title\":\"Caf\xe9\\u001b[31m\",\"url\":\"https://cafe.example\"},{\"type\":\"page\",\"title\":\"XSS\",\"url\":\"javascript:alert(1)\"},{\"type\":\"page\",\"title\":\"Dev\",\"url\":\"devtools://devtools/bundled/inspector.html\"},{\"type\":\"page\",\"title\":\"OldDev\",\"url\":\"chrome-devtools://devtools/bundled/inspector.html\"},{\"type\":\"page\",\"title\":\"Inj\",\"url\":\"https://bad.example\\nquit\"}]";
    let body = extract_http_200_body(raw_resp).expect("lossy utf8 body");
    let chrome = spec_by_id("chrome").expect("chrome spec");
    let tabs = parse_cdp_targets_json(&body, chrome);
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs[0].url, "https://cafe.example");
    assert_eq!(tabs[0].title, "Caf\u{fffd}[31m");

    let corrupt = extract_http_200_body(b"HTTP/1.1 200 OK\r\n\r\n\xff\xfe{malformed").unwrap();
    assert!(parse_cdp_targets_json(&corrupt, chrome).is_empty());
}
