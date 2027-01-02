use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use url::{Host, Url};

use super::dav::DavTransport;
use super::endpoint::Endpoint;

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

type Job = Box<dyn FnOnce(&reqwest::Client, &tokio::runtime::Runtime) + Send>;

pub(super) struct ReqwestWorkerTransport {
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
}

impl ReqwestWorkerTransport {
    pub(super) fn spawn() -> anyhow::Result<Self> {
        let (job_tx, job_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("spark-webdav".to_string())
            .spawn(move || worker_loop(job_rx, ready_tx))
            .context("failed to start the WebDAV worker thread")?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                jobs: Some(job_tx),
                worker: Some(worker),
            }),
            Ok(Err(err)) => {
                let _ = worker.join();
                Err(err)
            }
            Err(_) => {
                drop(job_tx);
                let _ = worker.join();
                bail!("timed out starting the WebDAV worker");
            }
        }
    }
}

impl Drop for ReqwestWorkerTransport {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl DavTransport for ReqwestWorkerTransport {
    fn send(&self, endpoint: &Endpoint, call: DavCall<'_>) -> anyhow::Result<DavResponse> {
        let ep = endpoint.clone();
        let method = call.method;
        let url = call.url.to_owned();
        let body = call.body;
        let content_type = call.content_type.map(ToOwned::to_owned);
        let headers: Vec<(String, String)> = call
            .extra_headers
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let action = call.action.to_owned();
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let job: Job = Box::new(move |http, runtime| {
            let borrowed: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let output = runtime.block_on(send_dav(
                http,
                &ep,
                DavCall {
                    method,
                    url: &url,
                    body,
                    content_type: content_type.as_deref(),
                    extra_headers: &borrowed,
                    action: &action,
                },
            ));
            let _ = reply_tx.send(output);
        });
        self.jobs
            .as_ref()
            .context("WebDAV worker is not running")?
            .send(job)
            .map_err(|_| anyhow!("WebDAV worker is not running"))?;
        reply_rx
            .recv()
            .context("WebDAV worker disconnected")
            .flatten()
    }
}

fn worker_loop(jobs: Receiver<Job>, ready: Sender<anyhow::Result<()>>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = ready.send(Err(anyhow!("failed to start the WebDAV runtime: {err}")));
            return;
        }
    };
    let http = match build_http_client() {
        Ok(http) => http,
        Err(err) => {
            let _ = ready.send(Err(err));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    while let Ok(job) = jobs.recv() {
        job(&http, &runtime);
    }
}

/// Returns true when `url` targets loopback (`localhost`, `127.0.0.0/8`, `::1`) or RFC1918 LAN.
pub fn is_loopback_or_private_lan_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private(),
        Some(Host::Ipv6(ip)) => {
            ip.is_loopback()
                || ip
                    .to_ipv4_mapped()
                    .is_some_and(|v4| v4.is_loopback() || v4.is_private())
        }
        None => false,
    }
}

pub(super) fn url_has_dot_segment(raw: &str) -> bool {
    let Some((_, after_scheme)) = raw.split_once("://") else {
        return false;
    };
    let path = after_scheme
        .split(['?', '#'])
        .next()
        .unwrap_or(after_scheme);
    let Some((_, path)) = path.split_once('/') else {
        return false;
    };
    path.split('/')
        .any(|segment| segment == "." || segment == "..")
}

pub(super) fn check_http_scheme_policy(url: &Url, allow_insecure_http: bool) -> anyhow::Result<()> {
    if url.scheme() != "http" {
        return Ok(());
    }
    if !is_loopback_or_private_lan_host(url) {
        bail!(
            "WebDAV over plain http:// is only permitted for localhost or RFC1918 private LAN hosts; use https://"
        );
    }
    if !allow_insecure_http {
        bail!(
            "WebDAV server URL uses insecure http://; use https:// or enable allow_insecure_http for localhost / private LAN"
        );
    }
    Ok(())
}

pub(super) fn enforce_transport_security(
    raw_url: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<()> {
    let parsed = Url::parse(raw_url).context("WebDAV request URL is invalid")?;
    match parsed.scheme() {
        "https" => Ok(()),
        "http" => check_http_scheme_policy(&parsed, allow_insecure_http),
        _ => bail!("WebDAV request URL must use https:// (or opt-in private LAN http://)"),
    }
}

fn build_http_client() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .http1_only()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .user_agent("draki-spark-webdav/0.1")
        .build()
        .context("failed to build the WebDAV HTTP client")
}

pub(super) struct DavCall<'a> {
    pub(super) method: reqwest::Method,
    pub(super) url: &'a str,
    pub(super) body: Option<Vec<u8>>,
    pub(super) content_type: Option<&'a str>,
    pub(super) extra_headers: &'a [(&'a str, &'a str)],
    pub(super) action: &'a str,
}

pub(super) struct DavResponse {
    pub(super) status: u16,
    pub(super) etag: Option<String>,
    pub(super) body: Vec<u8>,
}

pub(super) fn dav_method(name: &'static [u8]) -> anyhow::Result<reqwest::Method> {
    reqwest::Method::from_bytes(name)
        .with_context(|| format!("invalid HTTP method {}", String::from_utf8_lossy(name)))
}

async fn send_dav(
    http: &reqwest::Client,
    endpoint: &Endpoint,
    call: DavCall<'_>,
) -> anyhow::Result<DavResponse> {
    enforce_transport_security(call.url, endpoint.allow_insecure_http)?;
    let mut builder = http.request(call.method, call.url);
    if !endpoint.username.is_empty() || !endpoint.password.is_empty() {
        builder = builder.basic_auth(&endpoint.username, Some(endpoint.password.as_str()));
    }
    for (name, value) in call.extra_headers {
        builder = builder.header(*name, *value);
    }
    if let Some(content_type) = call.content_type {
        builder = builder.header(reqwest::header::CONTENT_TYPE, content_type);
    }
    if let Some(body) = call.body {
        builder = builder.body(body);
    }
    let mut response = builder
        .send()
        .await
        .map_err(|err| map_transport_error(err, call.action, call.url))?;
    let status = response.status().as_u16();
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    if response
        .content_length()
        .is_some_and(|length| length > MAX_SNAPSHOT_BYTES as u64)
    {
        bail!(
            "WebDAV response is larger than {MAX_SNAPSHOT_BYTES} bytes while {}",
            call.action
        );
    }
    let mut body = Vec::new();
    loop {
        let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| map_transport_error(err, call.action, call.url))?
        else {
            break;
        };
        if body.len().saturating_add(chunk.len()) > MAX_SNAPSHOT_BYTES {
            bail!(
                "WebDAV response is larger than {MAX_SNAPSHOT_BYTES} bytes while {}",
                call.action
            );
        }
        body.extend_from_slice(&chunk);
    }
    Ok(DavResponse { status, etag, body })
}

fn map_transport_error(err: reqwest::Error, action: &str, url: &str) -> anyhow::Error {
    let detail = error_detail(&err);
    let lower = detail.to_ascii_lowercase();
    let tls_failure = lower.contains("tls")
        || lower.contains("certificate")
        || lower.contains("handshake")
        || lower.contains("rustls");
    let connection_refused = lower.contains("connection refused")
        || lower.contains("actively refused")
        || lower.contains("os error 61")
        || lower.contains("os error 111");
    if err.is_timeout() {
        anyhow!(
            "Timed out while {action}. Check the server URL and network, then try again. {detail}"
        )
    } else if tls_failure || (url.starts_with("https://") && !connection_refused) {
        anyhow!(
            "TLS error while {action}. Confirm the server certificate is valid and the URL is correct. {detail}"
        )
    } else if err.is_connect() || err.is_dns() || connection_refused {
        anyhow!(
            "Could not connect to the WebDAV server while {action}. Check the server URL, port, and network connection. {detail}"
        )
    } else {
        anyhow!("Network error while {action}: {detail}")
    }
}

fn error_detail(err: &reqwest::Error) -> String {
    let mut detail = err.to_string();
    let mut source = std::error::Error::source(err);
    while let Some(inner) = source {
        let text = inner.to_string();
        if !detail.contains(&text) {
            detail.push_str(": ");
            detail.push_str(&text);
        }
        source = inner.source();
    }
    detail
}
