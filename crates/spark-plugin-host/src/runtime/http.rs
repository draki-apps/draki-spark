use std::error::Error as StdError;
use std::future::Future;
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use url::Url;

use super::{MAX_HTTP_BODY, StoreState, draki};

pub(super) const MAX_HTTP_REDIRECTS: usize = 5;
const MAX_HTTP_TIMEOUT_MS: u32 = 4_000;

pub(super) struct HopSpec {
    pub method: reqwest::Method,
    pub url: Url,
    pub is_loopback: bool,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub remaining: Duration,
}

pub(super) trait HttpStream {
    fn status_u16(&self) -> u16;
    fn headers(&self) -> &reqwest::header::HeaderMap;
    fn declared_len(&self) -> Option<u64>;
    fn next_chunk(&mut self) -> impl Future<Output = Result<Option<Vec<u8>>, String>> + Send;
}

struct ReqwestStream(reqwest::Response);

impl HttpStream for ReqwestStream {
    fn status_u16(&self) -> u16 {
        self.0.status().as_u16()
    }

    fn headers(&self) -> &reqwest::header::HeaderMap {
        self.0.headers()
    }

    fn declared_len(&self) -> Option<u64> {
        self.0.content_length()
    }

    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.0
            .chunk()
            .await
            .map(|opt| opt.map(|bytes| bytes.to_vec()))
            .map_err(|err| sanitize_http_error(&err))
    }
}

impl wasmtime_wasi::WasiView for StoreState {
    fn ctx(&mut self) -> wasmtime_wasi::WasiCtxView<'_> {
        wasmtime_wasi::WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl StoreState {
    pub(super) async fn perform_http(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
    ) -> Result<draki::spark_plugin::types::HttpResponse, String> {
        let http = self.http.clone();
        let http_loopback = self.http_loopback.clone();
        self.perform_http_with(req, move |hop| {
            let client = if hop.is_loopback {
                http_loopback.clone()
            } else {
                http.clone()
            };
            async move {
                let mut builder = client.request(hop.method, hop.url).timeout(hop.remaining);
                for (name, value) in &hop.headers {
                    builder = builder.header(name.as_str(), value.as_str());
                }
                if let Some(payload) = hop.body {
                    builder = builder.body(payload);
                }
                builder
                    .send()
                    .await
                    .map(ReqwestStream)
                    .map_err(|err| sanitize_http_error(&err))
            }
        })
        .await
    }

    pub(super) async fn perform_http_with<F, Fut, S>(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
        mut send_hop: F,
    ) -> Result<draki::spark_plugin::types::HttpResponse, String>
    where
        F: FnMut(HopSpec) -> Fut,
        Fut: Future<Output = Result<S, String>>,
        S: HttpStream,
    {
        if self.cancel.is_cancelled() || self.scope_cancel.is_cancelled() {
            return Err("canceled".to_string());
        }
        let mut checked = self
            .guard
            .check_http_target(&req.url)
            .map_err(|err| err.to_string())?;
        let mut method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|_| format!("unsupported method `{}`", req.method))?;
        if !allowed_method(&method) {
            return Err(format!("method `{}` is not allowed", req.method));
        }
        let mut body = match req.body {
            Some(bytes) if bytes.len() > MAX_HTTP_BODY => {
                return Err("request body exceeds 1 MiB".to_string());
            }
            other => other,
        };
        let mut headers: Vec<(String, String)> = req
            .headers
            .into_iter()
            .take(40)
            .filter(|header| usable_header(&header.name, &header.value))
            .map(|header| (header.name, header.value))
            .collect();

        let timeout_ms = req
            .timeout_ms
            .unwrap_or(MAX_HTTP_TIMEOUT_MS)
            .clamp(1, MAX_HTTP_TIMEOUT_MS);
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let cancel = self.cancel.clone();
        let scope_cancel = self.scope_cancel.clone();

        for hop in 0..=MAX_HTTP_REDIRECTS {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err("http error: request timed out".to_string());
            }
            let spec = HopSpec {
                method: method.clone(),
                url: checked.url.clone(),
                is_loopback: checked.is_loopback,
                headers: headers.clone(),
                body: body.clone(),
                remaining,
            };
            let response = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err("canceled".to_string()),
                _ = scope_cancel.cancelled() => return Err("canceled".to_string()),
                _ = tokio::time::sleep(remaining) => {
                    return Err("http error: request timed out".to_string());
                }
                response = send_hop(spec) => response,
            }?;
            let status = response.status_u16();
            if is_redirect_status(status) {
                if hop >= MAX_HTTP_REDIRECTS {
                    return Err("http error: too many redirects".to_string());
                }
                let next_url = resolve_redirect_url(&checked.url, response.headers())?;
                let next_checked = self
                    .guard
                    .check_http_target(next_url.as_str())
                    .map_err(|err| err.to_string())?;
                if !same_origin(&checked.url, &next_checked.url) {
                    strip_cross_origin_headers(&mut headers);
                }
                if status == 303
                    || ((status == 301 || status == 302) && method == reqwest::Method::POST)
                {
                    if method != reqwest::Method::HEAD {
                        method = reqwest::Method::GET;
                    }
                    body = None;
                    headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
                }
                checked = next_checked;
                continue;
            }
            let out_headers = response_headers(response.headers());
            let out_body = read_body(response, deadline, &cancel, &scope_cancel).await?;
            return Ok(draki::spark_plugin::types::HttpResponse {
                status,
                headers: out_headers,
                body: out_body,
            });
        }
        Err("http error: too many redirects".to_string())
    }
}

fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn resolve_redirect_url(
    current: &Url,
    headers: &reqwest::header::HeaderMap,
) -> Result<Url, String> {
    let raw = headers
        .get(reqwest::header::LOCATION)
        .ok_or_else(|| "http error: redirect missing location".to_string())?
        .to_str()
        .map_err(|_| "http error: invalid redirect location".to_string())?
        .trim();
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return Err("http error: invalid redirect location".to_string());
    }
    current
        .join(raw)
        .map_err(|_| "http error: invalid redirect location".to_string())
}

fn same_origin(left: &Url, right: &Url) -> bool {
    left.scheme() == right.scheme()
        && left.host_str() == right.host_str()
        && left.port_or_known_default() == right.port_or_known_default()
}

fn strip_cross_origin_headers(headers: &mut Vec<(String, String)>) {
    headers.retain(|(name, _)| {
        !matches!(
            name.to_ascii_lowercase().as_str(),
            "authorization" | "cookie" | "cookie2" | "x-api-key"
        )
    });
}

pub(super) fn sanitize_http_error(err: &reqwest::Error) -> String {
    if error_chain_mentions_ssrf(err) {
        return "http error: blocked ssrf target".to_string();
    }
    if err.is_timeout() {
        return "http error: request timed out".to_string();
    }
    if err.is_redirect() {
        return "http error: too many redirects".to_string();
    }
    if err.is_connect() {
        return "http error: connection failed".to_string();
    }
    if err.is_body() || err.is_decode() {
        return "http error: failed to read response body".to_string();
    }
    if err.is_request() {
        return "http error: invalid request".to_string();
    }
    "http error: transport failure".to_string()
}

fn error_chain_mentions_ssrf(err: &(dyn StdError + 'static)) -> bool {
    let mut current: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(cause) = current {
        if cause.to_string().contains("blocked ssrf") {
            return true;
        }
        current = cause.source();
    }
    false
}

pub(super) fn allowed_method(method: &reqwest::Method) -> bool {
    method == reqwest::Method::GET
        || method == reqwest::Method::HEAD
        || method == reqwest::Method::POST
        || method == reqwest::Method::PUT
        || method == reqwest::Method::PATCH
        || method == reqwest::Method::DELETE
}

pub(super) fn usable_header(name: &str, value: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && value.len() <= 8 * 1024
        && name
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b':')
        && !value.bytes().any(|byte| byte == b'\r' || byte == b'\n')
        && !is_blocked_header(name)
}

fn is_blocked_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "upgrade"
            | "proxy-authorization"
            | "te"
            | "trailer"
    )
}

fn response_headers(
    headers: &reqwest::header::HeaderMap,
) -> Vec<draki::spark_plugin::types::HttpHeader> {
    headers
        .iter()
        .take(64)
        .filter_map(|(name, value)| {
            let value = value.to_str().ok()?;
            if value.len() > 8 * 1024 {
                return None;
            }
            Some(draki::spark_plugin::types::HttpHeader {
                name: name.to_string(),
                value: value.to_string(),
            })
        })
        .collect()
}

async fn read_body<S: HttpStream>(
    mut response: S,
    deadline: Instant,
    cancel: &CancellationToken,
    scope_cancel: &CancellationToken,
) -> Result<Vec<u8>, String> {
    let declared_len = response.declared_len();
    if declared_len.is_some_and(|len| len > MAX_HTTP_BODY as u64) {
        return Err("response body exceeds 1 MiB".to_string());
    }
    let initial_cap = declared_len
        .and_then(|len| usize::try_from(len).ok())
        .map_or(0, |len| len.min(64 * 1024));
    let mut body = Vec::with_capacity(initial_cap);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("http error: request timed out".to_string());
        }
        let next_chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("canceled".to_string()),
            _ = scope_cancel.cancelled() => return Err("canceled".to_string()),
            _ = tokio::time::sleep(remaining) => {
                return Err("http error: request timed out".to_string());
            }
            chunk = response.next_chunk() => chunk,
        };
        let Some(chunk) = next_chunk? else {
            break;
        };
        if body.len().saturating_add(chunk.len()) > MAX_HTTP_BODY {
            return Err("response body exceeds 1 MiB".to_string());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
