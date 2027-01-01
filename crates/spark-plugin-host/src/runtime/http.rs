use std::error::Error as StdError;
use std::time::Duration;

use super::{MAX_HTTP_BODY, StoreState, draki};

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
        if self.cancel.is_cancelled() || self.scope_cancel.is_cancelled() {
            return Err("canceled".to_string());
        }
        let url = self
            .guard
            .check_http_url(&req.url)
            .map_err(|err| err.to_string())?;
        let method = reqwest::Method::from_bytes(req.method.as_bytes())
            .map_err(|_| format!("unsupported method `{}`", req.method))?;
        if !allowed_method(&method) {
            return Err(format!("method `{}` is not allowed", req.method));
        }
        let timeout_ms = req.timeout_ms.unwrap_or(4_000).clamp(1, 4_000);
        let mut builder = self
            .http
            .request(method, url)
            .timeout(Duration::from_millis(u64::from(timeout_ms)));
        for header in req.headers.into_iter().take(40) {
            if usable_header(&header.name, &header.value) {
                builder = builder.header(header.name, header.value);
            }
        }
        if let Some(body) = req.body {
            if body.len() > MAX_HTTP_BODY {
                return Err("request body exceeds 1 MiB".to_string());
            }
            builder = builder.body(body);
        }
        let cancel = self.cancel.clone();
        let scope_cancel = self.scope_cancel.clone();
        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err("canceled".to_string()),
            _ = scope_cancel.cancelled() => return Err("canceled".to_string()),
            response = builder.send() => response,
        };
        let response = response.map_err(|err| sanitize_http_error(&err))?;
        let status = response.status().as_u16();
        let headers = response_headers(response.headers());
        let body = read_body(response).await?;
        Ok(draki::spark_plugin::types::HttpResponse {
            status,
            headers,
            body,
        })
    }
}

pub(super) fn sanitize_http_error(err: &reqwest::Error) -> String {
    if error_chain_mentions_ssrf(err) {
        return "http error: blocked ssrf target".to_string();
    }
    if err.is_timeout() {
        return "http error: request timed out".to_string();
    }
    if err.is_redirect() {
        return "http error: redirects are not allowed".to_string();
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

fn allowed_method(method: &reqwest::Method) -> bool {
    method == reqwest::Method::GET
        || method == reqwest::Method::HEAD
        || method == reqwest::Method::POST
        || method == reqwest::Method::PUT
        || method == reqwest::Method::PATCH
        || method == reqwest::Method::DELETE
}

fn usable_header(name: &str, value: &str) -> bool {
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

async fn read_body(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_HTTP_BODY as u64)
    {
        return Err("response body exceeds 1 MiB".to_string());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|err| sanitize_http_error(&err))?
    {
        if body.len() >= MAX_HTTP_BODY {
            break;
        }
        let room = MAX_HTTP_BODY - body.len();
        if chunk.len() > room {
            body.extend_from_slice(&chunk[..room]);
            break;
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::{allowed_method, sanitize_http_error, usable_header};
    use crate::runtime::setup::build_http;

    #[test]
    fn header_and_method_guards_block_smuggling_and_crlf() {
        assert!(usable_header("Accept", "application/json"));
        assert!(!usable_header("Host", "evil.example"));
        assert!(!usable_header("host", "evil.example"));
        assert!(!usable_header("Transfer-Encoding", "chunked"));
        assert!(!usable_header("Proxy-Authorization", "Basic abc"));
        assert!(!usable_header("X-Bad", "ok\r\nInjected: 1"));
        assert!(!usable_header("Bad:Name", "val"));
        assert!(!usable_header("", "val"));

        assert!(allowed_method(&reqwest::Method::GET));
        assert!(allowed_method(&reqwest::Method::POST));
        assert!(!allowed_method(&reqwest::Method::CONNECT));
        assert!(!allowed_method(&reqwest::Method::TRACE));
    }

    #[tokio::test]
    async fn sanitize_http_error_strips_urls_tokens_and_flags_ssrf_dns() {
        let client = build_http().unwrap();
        let secret_url = format!("{}://localhost:9/path?api_key=super_secret_token", "https");
        let err = client.get(&secret_url).send().await.unwrap_err();
        let sanitized = sanitize_http_error(&err);
        assert_eq!(sanitized, "http error: blocked ssrf target");
        assert!(!sanitized.contains("localhost"));
        assert!(!sanitized.contains("super_secret_token"));

        let closed_ip = format!("{}://127.0.0.1:1/secret-endpoint?token=abc", "http");
        let raw_client = reqwest::Client::builder().no_proxy().build().unwrap();
        let conn_err = raw_client.get(&closed_ip).send().await.unwrap_err();
        let conn_msg = sanitize_http_error(&conn_err);
        assert!(!conn_msg.contains("127.0.0.1"));
        assert!(!conn_msg.contains("secret-endpoint"));
        assert!(!conn_msg.contains("token=abc"));
        assert!(conn_msg.starts_with("http error:"));
    }
}
