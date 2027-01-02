use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

use crate::TaskScope;

#[derive(Debug, Clone)]
pub(super) struct CapturedHttpRequest {
    pub(super) method: String,
    pub(super) path_and_query: String,
    pub(super) headers: BTreeMap<String, String>,
    pub(super) body: Vec<u8>,
}

impl CapturedHttpRequest {
    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    pub(super) fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).expect("request body must be valid JSON")
    }
}

pub(super) struct ScriptedResponse {
    pub(super) status_line: String,
    pub(super) content_type: String,
    pub(super) first_chunks: Vec<Vec<u8>>,
    pub(super) first_chunk_flushed: Option<Arc<Notify>>,
    pub(super) release_remaining: Option<Arc<Notify>>,
    pub(super) remaining_chunks: Vec<Vec<u8>>,
}

impl ScriptedResponse {
    pub(super) fn sse_chunks(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            status_line: "200 OK".to_string(),
            content_type: "text/event-stream".to_string(),
            first_chunks: chunks,
            first_chunk_flushed: None,
            release_remaining: None,
            remaining_chunks: Vec::new(),
        }
    }

    pub(super) fn ndjson_chunks(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            status_line: "200 OK".to_string(),
            content_type: "application/x-ndjson".to_string(),
            first_chunks: chunks,
            first_chunk_flushed: None,
            release_remaining: None,
            remaining_chunks: Vec::new(),
        }
    }

    pub(super) fn json_error(status_line: &str, body_json: &str) -> Self {
        Self {
            status_line: status_line.to_string(),
            content_type: "application/json".to_string(),
            first_chunks: vec![body_json.as_bytes().to_vec()],
            first_chunk_flushed: None,
            release_remaining: None,
            remaining_chunks: Vec::new(),
        }
    }
}

/// RAII local TCP HTTP server managed by [`TaskScope`].
pub(super) struct MockAiServer {
    addr: SocketAddr,
    captured: Arc<Mutex<Vec<CapturedHttpRequest>>>,
    scope: TaskScope,
}

impl Drop for MockAiServer {
    fn drop(&mut self) {
        self.scope.cancel();
    }
}

impl MockAiServer {
    pub(super) async fn start(response: ScriptedResponse) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback TcpListener");
        let addr = listener.local_addr().expect("local_addr");
        let captured = Arc::new(Mutex::new(Vec::new()));
        let scope = TaskScope::new();

        let captured_ref = Arc::clone(&captured);
        let cancel = scope.token();
        let serve = serve_once(listener, response, captured_ref);
        scope.spawn(async move {
            tokio::select! {
                () = cancel.cancelled() => {}
                () = serve => {}
            }
        });

        Self {
            addr,
            captured,
            scope,
        }
    }

    pub(super) fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.addr.port())
    }

    pub(super) fn requests(&self) -> Vec<CapturedHttpRequest> {
        let guard = self.captured.lock().expect("captured mutex poisoned");
        guard.clone()
    }

    pub(super) async fn close(&self) {
        self.scope.close().await;
    }
}

async fn serve_once(
    listener: TcpListener,
    script: ScriptedResponse,
    captured: Arc<Mutex<Vec<CapturedHttpRequest>>>,
) {
    let Ok((mut stream, _)) = listener.accept().await else {
        return;
    };
    let Some(req) = read_http_request(&mut stream).await else {
        return;
    };
    {
        let mut guard = captured.lock().expect("captured mutex poisoned");
        guard.push(req);
    }

    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        script.status_line, script.content_type
    );
    if stream.write_all(header.as_bytes()).await.is_err() {
        return;
    }

    for part in &script.first_chunks {
        if write_http_chunk(&mut stream, part).await.is_err() {
            return;
        }
    }
    if let Some(flushed) = &script.first_chunk_flushed {
        flushed.notify_one();
    }
    if let Some(gate) = &script.release_remaining {
        gate.notified().await;
    }
    for part in &script.remaining_chunks {
        if write_http_chunk(&mut stream, part).await.is_err() {
            return;
        }
    }
    let _ = stream.write_all(b"0\r\n\r\n").await;
    let _ = stream.flush().await;
}

async fn write_http_chunk(stream: &mut TcpStream, data: &[u8]) -> std::io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let prefix = format!("{:X}\r\n", data.len());
    stream.write_all(prefix.as_bytes()).await?;
    stream.write_all(data).await?;
    stream.write_all(b"\r\n").await?;
    stream.flush().await
}

async fn read_http_request(stream: &mut TcpStream) -> Option<CapturedHttpRequest> {
    let mut buf = Vec::with_capacity(2048);
    let mut scratch = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut scratch).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&scratch[..n]);
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
    };

    let header_text = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path_and_query = parts.next()?.to_string();

    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }

    let content_length = headers
        .get("content-length")
        .and_then(|val| val.parse::<usize>().ok())
        .unwrap_or(0);
    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = stream.read(&mut scratch).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&scratch[..n]);
    }
    let available = buf.len().saturating_sub(body_start).min(content_length);
    let body = buf[body_start..body_start + available].to_vec();

    Some(CapturedHttpRequest {
        method,
        path_and_query,
        headers,
        body,
    })
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|win| win == b"\r\n\r\n")
}
