use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::super::*;

pub(super) const PASSWORD: &str = "pw-fixture";

pub(super) const USERNAME: &str = "nutstore";

pub(super) fn config_for(server: &MockServer, remote_path: &str) -> WebDavConfig {
    WebDavConfig {
        enabled: true,
        server_url: format!("http://127.0.0.1:{}/dav/", server.addr.port()),
        username: USERNAME.to_string(),
        password: PASSWORD.to_string(),
        remote_path: remote_path.to_string(),
        allow_insecure_http: true,
        ..WebDavConfig::default()
    }
}

pub(super) fn snapshot_with(files: BTreeMap<String, serde_json::Value>) -> ConfigSnapshot {
    ConfigSnapshot {
        schema_version: SCHEMA_VERSION,
        updated_at_ms: 1_700_000_000_000,
        device_name: "test".to_string(),
        files,
        notes: None,
    }
}

pub(super) fn methods(server: &MockServer) -> Vec<String> {
    server
        .requests()
        .into_iter()
        .map(|request| request.method)
        .collect()
}

pub(super) fn header_value(request: &CapturedRequest, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
}

pub(super) fn basic_authorization(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        base64_encode(format!("{username}:{password}").as_bytes())
    )
}

pub(super) fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    let mut index = 0;
    while index + 3 <= input.len() {
        let chunk = (u32::from(input[index]) << 16)
            | (u32::from(input[index + 1]) << 8)
            | u32::from(input[index + 2]);
        encoded.push(TABLE[((chunk >> 18) & 0x3f) as usize] as char);
        encoded.push(TABLE[((chunk >> 12) & 0x3f) as usize] as char);
        encoded.push(TABLE[((chunk >> 6) & 0x3f) as usize] as char);
        encoded.push(TABLE[(chunk & 0x3f) as usize] as char);
        index += 3;
    }
    let rest = input.len() - index;
    if rest == 1 {
        let chunk = u32::from(input[index]) << 16;
        encoded.push(TABLE[((chunk >> 18) & 0x3f) as usize] as char);
        encoded.push(TABLE[((chunk >> 12) & 0x3f) as usize] as char);
        encoded.push('=');
        encoded.push('=');
    } else if rest == 2 {
        let chunk = (u32::from(input[index]) << 16) | (u32::from(input[index + 1]) << 8);
        encoded.push(TABLE[((chunk >> 18) & 0x3f) as usize] as char);
        encoded.push(TABLE[((chunk >> 12) & 0x3f) as usize] as char);
        encoded.push(TABLE[((chunk >> 6) & 0x3f) as usize] as char);
        encoded.push('=');
    }
    encoded
}

#[derive(Clone, Debug)]
pub(super) struct CapturedRequest {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

pub(super) struct MockReply {
    status: u16,
    reason: &'static str,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    content_length: Option<usize>,
    chunked_len: Option<usize>,
}

impl MockReply {
    pub(super) fn status(status: u16, reason: &'static str) -> Self {
        Self {
            status,
            reason,
            headers: Vec::new(),
            body: Vec::new(),
            content_length: None,
            chunked_len: None,
        }
    }

    pub(super) fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub(super) fn with_body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    pub(super) fn with_content_length(mut self, len: usize) -> Self {
        self.content_length = Some(len);
        self
    }

    pub(super) fn chunked(mut self, len: usize) -> Self {
        self.chunked_len = Some(len);
        self
    }
}

pub(super) struct MockServer {
    pub(super) addr: SocketAddr,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
    log: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl MockServer {
    pub(super) fn spawn<F>(handler: F) -> Self
    where
        F: Fn(&CapturedRequest) -> MockReply + Send + Sync + 'static,
    {
        let log = Arc::new(Mutex::new(Vec::new()));
        let log_for_thread = Arc::clone(&log);
        let handler = Arc::new(handler);
        let (addr_tx, addr_rx) = std::sync::mpsc::channel();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        let handle = std::thread::Builder::new()
            .name("spark-webdav-mock".to_string())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async move {
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    let addr = listener.local_addr().unwrap();
                    addr_tx.send(addr).unwrap();
                    let mut shutdown_rx = shutdown_rx;
                    loop {
                        tokio::select! {
                            _ = &mut shutdown_rx => break,
                            accepted = listener.accept() => {
                                let Ok((mut socket, _)) = accepted else { break };
                                if let Some(request) = read_request(&mut socket).await {
                                    log_for_thread.lock().unwrap().push(request.clone());
                                    let reply = handler(&request);
                                    write_reply(&mut socket, &reply).await;
                                }
                            }
                        }
                    }
                });
            })
            .unwrap();
        let addr = addr_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("mock webdav server did not start");
        Self {
            addr,
            shutdown: Some(shutdown_tx),
            handle: Some(handle),
            log,
        }
    }

    pub(super) fn requests(&self) -> Vec<CapturedRequest> {
        self.log.lock().unwrap().clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

async fn read_request(socket: &mut tokio::net::TcpStream) -> Option<CapturedRequest> {
    use tokio::io::AsyncReadExt;
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let header_end = loop {
        let read = tokio::time::timeout(Duration::from_secs(2), socket.read(&mut chunk)).await;
        let count = match read {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return None,
            Ok(Ok(count)) => count,
        };
        buffer.extend_from_slice(&chunk[..count]);
        if !is_http_request_prefix(&buffer) {
            return None;
        }
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            break position;
        }
        if buffer.len() > 64 * 1024 {
            return None;
        }
    };
    let header_text = String::from_utf8_lossy(&buffer[..header_end]);
    let mut lines = header_text.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split(' ');
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut headers = Vec::new();
    let mut content_length = 0_usize;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_string();
        let value = value.trim().to_string();
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.parse().unwrap_or(0);
        }
        headers.push((name, value));
    }
    if content_length > 2 * 1024 * 1024 {
        return None;
    }
    let mut body = buffer[header_end + 4..].to_vec();
    while body.len() < content_length {
        let read = tokio::time::timeout(Duration::from_secs(2), socket.read(&mut chunk)).await;
        let count = match read {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
            Ok(Ok(count)) => count,
        };
        body.extend_from_slice(&chunk[..count]);
    }
    body.truncate(content_length);
    Some(CapturedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn is_http_request_prefix(buffer: &[u8]) -> bool {
    const METHODS: &[&[u8]] = &[
        b"PROPFIND",
        b"MKCOL",
        b"OPTIONS",
        b"HEAD",
        b"GET",
        b"PUT",
        b"DELETE",
        b"POST",
    ];
    METHODS
        .iter()
        .any(|method| buffer.starts_with(method) || method.starts_with(buffer))
}

async fn write_reply(socket: &mut tokio::net::TcpStream, reply: &MockReply) {
    use tokio::io::AsyncWriteExt;
    if let Some(total) = reply.chunked_len {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n",
            reply.status, reply.reason
        );
        for (name, value) in &reply.headers {
            head.push_str(name);
            head.push_str(": ");
            head.push_str(value);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        if socket.write_all(head.as_bytes()).await.is_err() {
            return;
        }
        let chunk = vec![b'x'; 64 * 1024];
        let mut sent = 0usize;
        while sent < total {
            let size = (total - sent).min(chunk.len());
            let header = format!("{size:x}\r\n");
            if socket.write_all(header.as_bytes()).await.is_err()
                || socket.write_all(&chunk[..size]).await.is_err()
                || socket.write_all(b"\r\n").await.is_err()
            {
                return;
            }
            sent += size;
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
        let _ = socket.flush().await;
        let _ = socket.shutdown().await;
        return;
    }
    let content_length = reply.content_length.unwrap_or(reply.body.len());
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status, reply.reason, content_length
    );
    for (name, value) in &reply.headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(&reply.body).await;
    let _ = socket.flush().await;
    let _ = socket.shutdown().await;
}
