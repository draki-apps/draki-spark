#![allow(unused_imports)]
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, InstallSummary, PlatformRelease, UpdateCheckResult, UpdateInstaller,
    UpdateListener, UpdateProgress, UpdateTransport, UpdaterConfig, UpdaterEngine, UpdaterError,
    UpdaterPlugin, compute_sha256_hex,
};
use draki_runtime::{AppCommand, AppLifecycle, DrakiPlugin, EngineKind};
use semver::Version;
use serde_json::json;
use updater_plus::{BlockMap, ByteRange, ChunkerConfig};

use super::engine::*;
use super::http::*;
use super::package::*;
use super::state::*;
use super::transport::*;

pub(super) fn drive<T>(future: impl std::future::Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test tokio runtime");
    runtime.block_on(future)
}
pub(super) struct TempTree {
    path: PathBuf,
}
impl TempTree {
    pub(super) fn new() -> Self {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "spark-updater-{}-{nanos}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}
impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
pub(super) struct MockServer {
    base: String,
    user_agents: Arc<Mutex<Vec<String>>>,
    shutdown: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl MockServer {
    pub(super) fn start(files: HashMap<String, Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock updater");
        let addr = listener.local_addr().expect("mock addr");
        let base = format!("http://{addr}");
        let files = Arc::new(files);
        let user_agents = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let files = Arc::clone(&files);
            let user_agents = Arc::clone(&user_agents);
            let shutdown = Arc::clone(&shutdown);
            move || serve(listener, files, user_agents, shutdown)
        });
        Self {
            base,
            user_agents,
            shutdown,
            thread: Some(thread),
        }
    }

    pub(super) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub(super) fn user_agents(&self) -> Vec<String> {
        self.user_agents.lock().expect("user agents").clone()
    }
}
impl Drop for MockServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let endpoint = self.base.trim_start_matches("http://");
        let _ = TcpStream::connect(endpoint);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
pub(super) fn serve(
    listener: TcpListener,
    files: Arc<HashMap<String, Vec<u8>>>,
    user_agents: Arc<Mutex<Vec<String>>>,
    shutdown: Arc<AtomicBool>,
) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = handle_client(&mut stream, &files, &user_agents);
            }
            Err(_) => break,
        }
    }
}
pub(super) fn handle_client(
    stream: &mut TcpStream,
    files: &HashMap<String, Vec<u8>>,
    user_agents: &Mutex<Vec<String>>,
) -> std::io::Result<()> {
    let mut collected = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        let read = stream.read(&mut buf)?;
        if read == 0 {
            break;
        }
        collected.extend_from_slice(&buf[..read]);
        if collected.windows(4).any(|window| window == b"\r\n\r\n") || collected.len() > 16_384 {
            break;
        }
    }
    let text = String::from_utf8_lossy(&collected);
    let mut lines = text.split("\r\n");
    let start = lines.next().unwrap_or("");
    let mut headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    if let Some((_, agent)) = headers.iter().find(|(name, _)| name == "user-agent") {
        user_agents.lock().expect("user agents").push(agent.clone());
    }
    let mut parts = start.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or(target);
    if method != "GET" {
        return write_response(
            stream,
            "405 Method Not Allowed",
            "text/plain",
            "",
            b"method",
        );
    }
    let Some(body) = files.get(path) else {
        return write_response(stream, "404 Not Found", "text/plain", "", b"not found");
    };
    let content_type = if path.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    };
    if let Some((start, end)) = parse_range(&headers) {
        if start >= usize_to_u64_test(body.len())
            || end >= usize_to_u64_test(body.len())
            || end < start
        {
            return write_response(
                stream,
                "416 Range Not Satisfiable",
                "text/plain",
                "",
                b"range",
            );
        }
        let start_index = usize::try_from(start).expect("range start");
        let end_index = usize::try_from(end).expect("range end");
        let slice = &body[start_index..=end_index];
        let extra = format!(
            "Content-Range: bytes {start}-{end}/{}\r\nAccept-Ranges: bytes\r\n",
            body.len()
        );
        return write_response(stream, "206 Partial Content", content_type, &extra, slice);
    }
    write_response(
        stream,
        "200 OK",
        content_type,
        "Accept-Ranges: bytes\r\n",
        body,
    )
}
pub(super) fn usize_to_u64_test(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
pub(super) fn parse_range(headers: &[(String, String)]) -> Option<(u64, u64)> {
    let value = headers.iter().find(|(name, _)| name == "range")?.1.as_str();
    let value = value.strip_prefix("bytes=")?;
    let (start, end) = value.split_once('-')?;
    if start.is_empty() || end.is_empty() {
        return None;
    }
    Some((start.parse().ok()?, end.parse().ok()?))
}
pub(super) fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n{extra_headers}\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}
pub(super) fn package_name(stem: &str) -> String {
    let extension = match std::env::consts::OS {
        "windows" => "exe",
        "linux" => "AppImage",
        _ => "dmg",
    };
    format!("{stem}.{extension}")
}
