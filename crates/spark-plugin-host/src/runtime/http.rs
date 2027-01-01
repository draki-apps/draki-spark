use std::time::Duration;

use super::setup::truncate_chars;
use super::{MAX_HTTP_BODY, StoreState, draki};

impl wasmtime_wasi::WasiView for StoreState {
    fn ctx(&mut self) -> wasmtime_wasi::WasiCtxView<'_> {
        wasmtime_wasi::WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl draki::spark_plugin::types::Host for StoreState {}

impl draki::spark_plugin::host::Host for StoreState {
    async fn is_canceled(&mut self) -> wasmtime::Result<bool> {
        Ok(self.cancel.is_cancelled() || self.scope_cancel.is_cancelled())
    }

    async fn http_fetch(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::HttpResponse, String>> {
        Ok(self.perform_http(req).await)
    }

    async fn kv_get(&mut self, key: String) -> wasmtime::Result<Option<String>> {
        Ok(self.host.kv_get(&self.plugin_id, &key))
    }

    async fn kv_set(&mut self, key: String, value: String) -> wasmtime::Result<Result<(), String>> {
        Ok(self.host.kv_set(&self.plugin_id, &key, &value))
    }

    async fn log(&mut self, level: String, message: String) -> wasmtime::Result<()> {
        let message = truncate_chars(&message, 2_000);
        eprintln!("spark-plugin[{}] {level}: {message}", self.plugin_id);
        Ok(())
    }
}

impl StoreState {
    async fn perform_http(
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
        let response = response.map_err(|err| err.to_string())?;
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
    while let Some(chunk) = response.chunk().await.map_err(|err| err.to_string())? {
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
    use super::{allowed_method, usable_header};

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
}
