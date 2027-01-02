use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use reqwest::header::{HeaderMap, HeaderValue, LOCATION};
use tokio_util::sync::CancellationToken;

use super::{HopSpec, HttpStream, MAX_HTTP_REDIRECTS, allowed_method, usable_header};
use crate::runtime::draki::spark_plugin::types::{HttpHeader, HttpRequest};
use crate::runtime::store::open_store;
use crate::runtime::{MAX_HTTP_BODY, WasmPluginHost};

fn build_target(scheme: &str, host: &str, path: &str) -> String {
    format!("{scheme}://{host}{path}")
}

struct MockStream {
    status: u16,
    headers: HeaderMap,
    declared_len: Option<u64>,
    chunks: VecDeque<Vec<u8>>,
    chunk_delay: Duration,
}

impl MockStream {
    fn ok(body: &[u8]) -> Self {
        Self {
            status: 200,
            headers: HeaderMap::new(),
            declared_len: Some(body.len() as u64),
            chunks: VecDeque::from([body.to_vec()]),
            chunk_delay: Duration::ZERO,
        }
    }

    fn redirect(status: u16, location: &str) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(LOCATION, HeaderValue::from_str(location).expect("location"));
        Self {
            status,
            headers,
            declared_len: Some(0),
            chunks: VecDeque::new(),
            chunk_delay: Duration::ZERO,
        }
    }
}

impl HttpStream for MockStream {
    fn status_u16(&self) -> u16 {
        self.status
    }
    fn headers(&self) -> &HeaderMap {
        &self.headers
    }
    fn declared_len(&self) -> Option<u64> {
        self.declared_len
    }
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        if !self.chunk_delay.is_zero() {
            tokio::time::sleep(self.chunk_delay).await;
        }
        Ok(self.chunks.pop_front())
    }
}

fn host_with_domains(domains: &[&str]) -> (tempfile::TempDir, WasmPluginHost) {
    let root = tempfile::tempdir().expect("tempdir");
    let plugin_dir = root.path().join("net");
    std::fs::create_dir_all(&plugin_dir).expect("plugin dir");
    let quoted = domains
        .iter()
        .map(|d| format!("\"{d}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = format!(
        "id = \"net\"\nname = \"Net\"\nversion = \"0.1.0\"\ndescription = \"net\"\n\
         entry = \"net.wasm\"\ntrigger = \"net\"\nicon_key = \"plugin\"\n\
         accent_hex = \"#111111\"\nplaceholder = \"net\"\n\n\
         [permissions]\ncapabilities = [\"http\"]\nallowed_domains = [{quoted}]\n"
    );
    std::fs::write(plugin_dir.join("spark-plugin.toml"), manifest).expect("write manifest");
    let host = WasmPluginHost::new(
        vec![plugin_dir],
        root.path().join("cache"),
        root.path().join("data"),
    )
    .expect("build host");
    (root, host)
}

fn req(method: &str, url: String) -> HttpRequest {
    HttpRequest {
        method: method.to_string(),
        url,
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(1_500),
    }
}

fn hdr(name: &str, value: &str) -> HttpHeader {
    HttpHeader {
        name: name.to_string(),
        value: value.to_string(),
    }
}

async fn redirect_responder(hop: HopSpec, hits: Arc<AtomicUsize>) -> Result<MockStream, String> {
    let gcp_meta = ["metadata", "google", "internal"].join(".");
    let unlisted = ["api", "github", "com"].join(".");
    let has_hdr = |key: &str| hop.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(key));
    assert!(hop.is_loopback);
    let stream = match hop.url.path() {
        "/ok-start" => {
            MockStream::redirect(302, &build_target("http", "127.0.0.1:8080", "/ok-final"))
        }
        "/ok-final" => MockStream::ok(if has_hdr("authorization") {
            b"kept-auth"
        } else {
            b"no-auth"
        }),
        "/cross-origin" => {
            MockStream::redirect(302, &build_target("http", "localhost:8080", "/inspect"))
        }
        "/inspect" => MockStream::ok(
            format!(
                "auth={},cookie={}",
                has_hdr("authorization"),
                has_hdr("cookie")
            )
            .as_bytes(),
        ),
        "/post-302" => {
            MockStream::redirect(302, &build_target("http", "127.0.0.1:8080", "/post-land"))
        }
        "/post-land" => MockStream::ok(
            format!(
                "method={},body_none={},ct={}",
                hop.method,
                hop.body.is_none(),
                has_hdr("content-type")
            )
            .as_bytes(),
        ),
        "/to-metadata-ip" => {
            MockStream::redirect(302, &build_target("https", "169.254.169.254", "/latest"))
        }
        "/to-metadata-dns" => MockStream::redirect(302, &build_target("https", &gcp_meta, "/v1")),
        "/to-unlisted-host" => {
            MockStream::redirect(302, &build_target("https", &unlisted, "/repos"))
        }
        "/to-file-scheme" => MockStream::redirect(302, &format!("{}:{}", "file", "/etc/passwd")),
        "/loop" => MockStream::redirect(302, &build_target("http", "127.0.0.1:8080", "/loop")),
        _ => {
            hits.fetch_add(1, Ordering::SeqCst);
            MockStream::ok(b"unexpected")
        }
    };
    Ok(stream)
}

#[tokio::test]
async fn blocks_ssrf_metadata_bad_schemes_methods_and_headers_before_transport() {
    let gh_host = ["api", "github", "com"].join(".");
    let gcp_meta = ["metadata", "google", "internal"].join(".");
    let gcp_upper = ["SUB", "METADATA", "GOOGLE", "INTERNAL"].join(".");
    let azure_meta = ["metadata", "azure", "internal"].join(".");
    let (_root, remote_only) = host_with_domains(&[gh_host.as_str()]);
    let entry = remote_only.find_plugin("net").expect("entry");
    let mut store = open_store(&remote_only.inner, &entry, &CancellationToken::new());
    let transport_calls = Arc::new(AtomicUsize::new(0));

    for bad_url in [
        format!("{}:{}", "file", "/etc/passwd"),
        build_target("ftp", &gh_host, "/archive"),
        format!("{}:{}", "javascript", "alert(1)"),
        build_target("http", &gh_host, "/plain"),
        build_target("http", "127.0.0.1:8080", "/unlisted"),
        build_target("https", "127.0.0.1:8443", "/unlisted"),
        build_target("https", "169.254.169.254", "/latest/meta-data/"),
        build_target("http", "169.254.169.254", "/latest/meta-data/"),
        build_target("https", &gcp_meta, "/computeMetadata/v1/"),
        build_target("https", &gcp_upper, "/v1"),
        build_target("https", &azure_meta, "/metadata/instance"),
        build_target("https", "[fe80::1]", "/"),
        build_target("https", "[fec0::1]", "/"),
        build_target("https", "[fd00:ec2::254]", "/latest/meta-data/"),
        build_target("https", "[2002:a9fe:a9fe::1]", "/"),
        build_target("https", "[::ffff:169.254.169.254]", "/"),
        build_target("http", "2130706433:8080", "/"),
    ] {
        let calls = Arc::clone(&transport_calls);
        let err = store
            .data_mut()
            .perform_http_with(req("GET", bad_url.clone()), move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                async { Ok(MockStream::ok(b"unreachable")) }
            })
            .await
            .expect_err(&bad_url);
        assert!(
            err.contains("scheme")
                || err.contains("ssrf")
                || err.contains("allowlisted")
                || err.contains("invalid"),
            "unexpected error for {bad_url}: {err}"
        );
    }
    assert_eq!(transport_calls.load(Ordering::SeqCst), 0);
    assert!(!allowed_method(&reqwest::Method::CONNECT));
    assert!(!allowed_method(&reqwest::Method::TRACE));
    assert!(!usable_header("Host", "evil"));
    assert!(!usable_header("Transfer-Encoding", "chunked"));
    assert!(!usable_header("X-Evil", "val\r\nInjected: 1"));
    assert!(usable_header("X-Custom-Token", "ok"));
}

#[tokio::test]
async fn revalidates_redirect_hops_rewrites_post_caps_loops_and_strips_cross_origin_secrets() {
    let (_root, host) = host_with_domains(&["127.0.0.1", "localhost"]);
    let entry = host.find_plugin("net").expect("entry");
    let mut store = open_store(&host.inner, &entry, &CancellationToken::new());
    let ssrf_hits = Arc::new(AtomicUsize::new(0));

    let mut same_req = req("GET", build_target("http", "127.0.0.1:8080", "/ok-start"));
    same_req.headers.push(hdr("Authorization", "Bearer secret"));
    let hits = Arc::clone(&ssrf_hits);
    let ok_resp = store
        .data_mut()
        .perform_http_with(same_req, |hop| redirect_responder(hop, Arc::clone(&hits)))
        .await
        .expect("same-origin redirect");
    assert_eq!(ok_resp.status, 200);
    assert_eq!(String::from_utf8_lossy(&ok_resp.body), "kept-auth");

    let mut cross_req = req(
        "GET",
        build_target("http", "127.0.0.1:8080", "/cross-origin"),
    );
    cross_req
        .headers
        .extend([hdr("Authorization", "Bearer secret"), hdr("Cookie", "s=1")]);
    let hits = Arc::clone(&ssrf_hits);
    let cross_resp = store
        .data_mut()
        .perform_http_with(cross_req, |hop| redirect_responder(hop, Arc::clone(&hits)))
        .await
        .expect("cross-origin redirect");
    assert_eq!(
        String::from_utf8_lossy(&cross_resp.body),
        "auth=false,cookie=false"
    );

    let mut post_req = req("POST", build_target("http", "127.0.0.1:8080", "/post-302"));
    post_req.body = Some(b"payload".to_vec());
    post_req
        .headers
        .push(hdr("Content-Type", "application/json"));
    let hits = Arc::clone(&ssrf_hits);
    let post_resp = store
        .data_mut()
        .perform_http_with(post_req, |hop| redirect_responder(hop, Arc::clone(&hits)))
        .await
        .expect("post 302 redirect");
    assert_eq!(
        String::from_utf8_lossy(&post_resp.body),
        "method=GET,body_none=true,ct=false"
    );

    assert_eq!(MAX_HTTP_REDIRECTS, 5);
    for (route, needle) in [
        ("/to-metadata-ip", "ssrf"),
        ("/to-metadata-dns", "ssrf"),
        ("/to-unlisted-host", "allowlisted"),
        ("/to-file-scheme", "scheme"),
        ("/loop", "too many redirects"),
    ] {
        let hits = Arc::clone(&ssrf_hits);
        let err = store
            .data_mut()
            .perform_http_with(
                req("GET", build_target("http", "127.0.0.1:8080", route)),
                |hop| redirect_responder(hop, Arc::clone(&hits)),
            )
            .await
            .expect_err(route);
        assert!(err.contains(needle), "{route}: {err}");
    }
    assert_eq!(ssrf_hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn enforces_body_size_caps_timeouts_and_cancellation() {
    let (_root, host) = host_with_domains(&["127.0.0.1"]);
    let entry = host.find_plugin("net").expect("entry");
    let cancel = CancellationToken::new();
    let mut store = open_store(&host.inner, &entry, &cancel);

    let mut huge_req = req("POST", build_target("http", "127.0.0.1:8080", "/upload"));
    huge_req.body = Some(vec![0u8; MAX_HTTP_BODY + 1]);
    let req_err = store
        .data_mut()
        .perform_http_with(huge_req, |_| async { Ok(MockStream::ok(b"no")) })
        .await
        .expect_err("oversized request body");
    assert!(req_err.contains("request body exceeds 1 MiB"), "{req_err}");

    let declared_err = store
        .data_mut()
        .perform_http_with(
            req("GET", build_target("http", "127.0.0.1:8080", "/declared")),
            |_| async {
                Ok(MockStream {
                    declared_len: Some(MAX_HTTP_BODY as u64 + 1),
                    ..MockStream::ok(&[])
                })
            },
        )
        .await
        .expect_err("declared Content-Length > 1 MiB");
    assert!(declared_err.contains("response body exceeds 1 MiB"));

    let chunked_err = store
        .data_mut()
        .perform_http_with(
            req("GET", build_target("http", "127.0.0.1:8080", "/chunked")),
            |_| async {
                Ok(MockStream {
                    declared_len: None,
                    chunks: (0..17).map(|_| vec![b'x'; 65_536]).collect(),
                    ..MockStream::ok(&[])
                })
            },
        )
        .await
        .expect_err("chunked body > 1 MiB");
    assert!(chunked_err.contains("response body exceeds 1 MiB"));

    let mut slow_req = req("GET", build_target("http", "127.0.0.1:8080", "/slow"));
    slow_req.timeout_ms = Some(40);
    let started = Instant::now();
    let timeout_err = store
        .data_mut()
        .perform_http_with(slow_req, |_| async {
            Ok(MockStream {
                declared_len: None,
                chunk_delay: Duration::from_secs(2),
                ..MockStream::ok(b"late")
            })
        })
        .await
        .expect_err("slow body read must time out");
    assert!(timeout_err.contains("timed out"), "{timeout_err}");
    assert!(started.elapsed() < Duration::from_secs(1));

    let killer = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(15)).await;
        killer.cancel();
    });
    let cancel_err = store
        .data_mut()
        .perform_http_with(
            req("GET", build_target("http", "127.0.0.1:8080", "/hang")),
            |_| async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok(MockStream::ok(b"never"))
            },
        )
        .await
        .expect_err("cancelled http request");
    assert_eq!(cancel_err, "canceled");
}
