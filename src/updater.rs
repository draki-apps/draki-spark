//! Signed, differential auto-update for Spark.
//!
//! Manifests, blockmaps, and artifacts are fetched over HTTPS with
//! [`ReqwestUpdateTransport`]. [`SparkPackageInstaller`] writes the verified
//! bytes atomically and launches the package with an argument vector, never a
//! shell. Tests can point the installer at a private directory and set
//! `dry_run` so the launch plan is recorded instead of executed.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, ByteRange, InstallSummary, UpdateCheckResult, UpdateInstaller, UpdateListener,
    UpdateProgress, UpdateTransport, UpdaterConfig, UpdaterEngine, UpdaterError, UpdaterPlugin,
};
use draki_runtime::AppHandle;
use serde::{Deserialize, Serialize};
use url::Url;

/// GitHub latest-download root for Spark release manifests and packages.
pub const DEFAULT_RELEASE_BASE_URL: &str =
    "https://github.com/draki-apps/spark/releases/latest/download";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// Maps an operating system and CPU architecture to a Spark manifest platform id.
///
/// Unknown targets return `"unknown"` so callers never invent a download triple.
pub fn manifest_platform_for(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("macos", "aarch64") => "macos-aarch64",
        ("macos", "x86_64") => "macos-x86_64",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        _ => "unknown",
    }
}

/// Manifest platform id for the binary currently being compiled.
pub fn current_manifest_platform() -> &'static str {
    manifest_platform_for(std::env::consts::OS, std::env::consts::ARCH)
}

/// Default HTTPS manifest URL for this host's platform triple.
pub fn default_manifest_url() -> String {
    let platform = current_manifest_platform();
    format!("{DEFAULT_RELEASE_BASE_URL}/update-manifest-{platform}.json")
}

/// HTTPS client that satisfies [`UpdateTransport`], including differential byte ranges.
///
/// The workspace `reqwest` client is async-only, so requests run on a private
/// current-thread Tokio runtime. That keeps the synchronous updater trait
/// callable from Spark's multi-thread runtime without nesting `block_on`.
pub struct ReqwestUpdateTransport {
    tx: Option<Sender<HttpJob>>,
    thread: Option<JoinHandle<()>>,
    https_only: bool,
}

impl ReqwestUpdateTransport {
    /// Builds an HTTPS-only transport whose `User-Agent` is `draki-spark/{version}`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(version: &str) -> Result<Self, UpdaterError> {
        Self::with_https_only(version, true)
    }

    /// `https_only` rejects `http://` and limits every hop to GitHub release hosts.
    ///
    /// Tests pass `false` so a loopback mock server can serve manifests.
    pub fn with_https_only(version: &str, https_only: bool) -> Result<Self, UpdaterError> {
        let restrict_hosts = https_only;
        let client = reqwest::Client::builder()
            .user_agent(format!("draki-spark/{version}"))
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(REQUEST_TIMEOUT)
            .https_only(https_only)
            .http1_only()
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() > 10 {
                    return attempt
                        .error(RejectedReleaseUrl("too many update redirects".to_owned()));
                }
                if restrict_hosts && let Err(message) = release_url_allowed(attempt.url(), false) {
                    return attempt.error(RejectedReleaseUrl(message));
                }
                attempt.follow()
            }))
            .build()
            .map_err(|err| {
                UpdaterError::Transport(format!("failed to build HTTP client: {err}"))
            })?;
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("spark-updater-http".to_owned())
            .spawn(move || http_worker(client, rx, ready_tx))
            .map_err(|err| {
                UpdaterError::Transport(format!("failed to start updater HTTP thread: {err}"))
            })?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx: Some(tx),
                thread: Some(thread),
                https_only,
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(UpdaterError::Transport(err))
            }
            Err(_) => {
                let _ = thread.join();
                Err(UpdaterError::Transport(
                    "updater HTTP thread exited before it was ready".to_owned(),
                ))
            }
        }
    }

    fn ensure_url(&self, url: &Url) -> Result<(), UpdaterError> {
        release_url_allowed(url, !self.https_only).map_err(UpdaterError::Transport)
    }

    fn enqueue(&self, job: HttpJob) -> Result<(), UpdaterError> {
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?;
        tx.send(job)
            .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))
    }

    fn fetch_limited(
        &self,
        url: &Url,
        range: Option<(u64, u64)>,
        max_bytes: u64,
    ) -> Result<Vec<u8>, UpdaterError> {
        self.ensure_url(url)?;
        let (reply, rx) = mpsc::channel();
        self.enqueue(HttpJob::Bytes {
            url: url.as_str().to_owned(),
            range,
            max_bytes,
            reply,
        })?;
        rx.recv()
            .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?
    }
}

impl Drop for ReqwestUpdateTransport {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl UpdateTransport for ReqwestUpdateTransport {
    fn fetch_manifest(&self, endpoint: &Url) -> Result<String, UpdaterError> {
        let bytes = self.fetch_limited(endpoint, None, MAX_MANIFEST_BYTES)?;
        String::from_utf8(bytes)
            .map_err(|err| UpdaterError::Transport(format!("update manifest is not UTF-8: {err}")))
    }

    fn download_artifact(
        &self,
        url: &Url,
        on_progress: &dyn Fn(UpdateProgress),
    ) -> Result<Vec<u8>, UpdaterError> {
        self.ensure_url(url)?;
        let (events, rx) = mpsc::channel();
        self.enqueue(HttpJob::Artifact {
            url: url.as_str().to_owned(),
            events,
        })?;
        loop {
            match rx
                .recv()
                .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?
            {
                ArtifactEvent::Progress(progress) => on_progress(progress),
                ArtifactEvent::Finished(result) => return result,
            }
        }
    }

    fn download_blockmap(&self, url: &Url) -> Result<Vec<u8>, UpdaterError> {
        self.fetch_limited(url, None, draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES)
    }

    fn download_ranges(
        &self,
        url: &Url,
        ranges: &[ByteRange],
    ) -> Result<Vec<Vec<u8>>, UpdaterError> {
        self.ensure_url(url)?;
        let mut bodies = Vec::with_capacity(ranges.len());
        for range in ranges {
            let bytes = self.fetch_limited(
                url,
                Some((range.start, range.end)),
                draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES,
            )?;
            let expected = range.len();
            if usize_to_u64(bytes.len()) != expected {
                return Err(UpdaterError::Transport(format!(
                    "range {}-{} returned {} bytes, expected {expected}",
                    range.start,
                    range.end,
                    bytes.len()
                )));
            }
            bodies.push(bytes);
        }
        Ok(bodies)
    }
}

enum HttpJob {
    Bytes {
        url: String,
        range: Option<(u64, u64)>,
        max_bytes: u64,
        reply: Sender<Result<Vec<u8>, UpdaterError>>,
    },
    Artifact {
        url: String,
        events: Sender<ArtifactEvent>,
    },
}

enum ArtifactEvent {
    Progress(UpdateProgress),
    Finished(Result<Vec<u8>, UpdaterError>),
}

fn http_worker(client: reqwest::Client, rx: Receiver<HttpJob>, ready: Sender<Result<(), String>>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = ready.send(Err(format!("failed to build updater runtime: {err}")));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    while let Ok(job) = rx.recv() {
        runtime.block_on(execute_job(&client, job));
    }
}

async fn execute_job(client: &reqwest::Client, job: HttpJob) {
    match job {
        HttpJob::Bytes {
            url,
            range,
            max_bytes,
            reply,
        } => {
            let result = fetch_bytes(client, &url, range, max_bytes).await;
            let _ = reply.send(result);
        }
        HttpJob::Artifact { url, events } => {
            let result = fetch_artifact(client, &url, &events).await;
            let _ = events.send(ArtifactEvent::Finished(result));
        }
    }
}

async fn fetch_bytes(
    client: &reqwest::Client,
    url: &str,
    range: Option<(u64, u64)>,
    max_bytes: u64,
) -> Result<Vec<u8>, UpdaterError> {
    if let Some((start, end)) = range
        && end < start
    {
        return Err(UpdaterError::Transport(format!(
            "invalid byte range {start}-{end}"
        )));
    }
    let response = send_get(client, url, range).await?;
    ensure_success(&response, url)?;
    let status = response.status().as_u16();
    let body = read_capped(response, max_bytes).await?;
    let Some((start, end)) = range else {
        return Ok(body);
    };
    let expected = end - start + 1;
    if usize_to_u64(body.len()) == expected {
        return Ok(body);
    }
    if status == 200
        && let Some(slice) = slice_inclusive(&body, start, end)?
    {
        return Ok(slice);
    }
    Err(UpdaterError::Transport(format!(
        "range {start}-{end} returned {} bytes",
        body.len()
    )))
}

async fn fetch_artifact(
    client: &reqwest::Client,
    url: &str,
    events: &Sender<ArtifactEvent>,
) -> Result<Vec<u8>, UpdaterError> {
    let response = send_get(client, url, None).await?;
    ensure_success(&response, url)?;
    let declared = response.content_length().unwrap_or(0);
    if declared > draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES {
        return Err(UpdaterError::Transport(format!(
            "artifact of {declared} bytes exceeds the configured limit"
        )));
    }
    let mut response = response;
    let mut body = Vec::new();
    let mut downloaded = 0u64;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                downloaded = downloaded.saturating_add(usize_to_u64(chunk.len()));
                if downloaded > draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES {
                    return Err(UpdaterError::Transport(
                        "artifact download exceeds the configured limit".to_owned(),
                    ));
                }
                body.extend_from_slice(&chunk);
                let total_bytes = if declared == 0 { downloaded } else { declared };
                let _ = events.send(ArtifactEvent::Progress(UpdateProgress {
                    downloaded_bytes: downloaded,
                    total_bytes,
                }));
            }
            Ok(None) => return Ok(body),
            Err(err) => return Err(UpdaterError::Transport(err.to_string())),
        }
    }
}

async fn send_get(
    client: &reqwest::Client,
    url: &str,
    range: Option<(u64, u64)>,
) -> Result<reqwest::Response, UpdaterError> {
    let mut request = client.get(url);
    if let Some((start, end)) = range {
        request = request.header("Range", format!("bytes={start}-{end}"));
    }
    request
        .send()
        .await
        .map_err(|err| UpdaterError::Transport(err.to_string()))
}

fn ensure_success(response: &reqwest::Response, url: &str) -> Result<(), UpdaterError> {
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(UpdaterError::Transport(format!("HTTP {status} for {url}")))
    }
}

async fn read_capped(
    mut response: reqwest::Response,
    max_bytes: u64,
) -> Result<Vec<u8>, UpdaterError> {
    if response.content_length().is_some_and(|len| len > max_bytes) {
        return Err(UpdaterError::Transport(format!(
            "response exceeds limit of {max_bytes} bytes"
        )));
    }
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let next = usize_to_u64(body.len()).saturating_add(usize_to_u64(chunk.len()));
                if next > max_bytes {
                    return Err(UpdaterError::Transport(format!(
                        "response exceeds limit of {max_bytes} bytes"
                    )));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(err) => return Err(UpdaterError::Transport(err.to_string())),
        }
    }
}

fn slice_inclusive(body: &[u8], start: u64, end: u64) -> Result<Option<Vec<u8>>, UpdaterError> {
    let start_index = u64_to_usize(start)?;
    let end_index = u64_to_usize(end)?;
    if end_index >= body.len() || start_index > end_index {
        return Ok(None);
    }
    Ok(Some(body[start_index..=end_index].to_vec()))
}

fn u64_to_usize(value: u64) -> Result<usize, UpdaterError> {
    usize::try_from(value).map_err(|_| {
        UpdaterError::Transport(format!("byte offset {value} is too large for this process"))
    })
}

fn usize_to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// How a verified package should be opened. `program` and `args` are passed
/// straight to [`std::process::Command`] — there is no shell in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub program: String,
    pub args: Vec<String>,
    pub make_executable: bool,
}

/// Chooses an installer command for `path` on `os` (`macos`, `linux`, or `windows`).
pub fn plan_package_launch(path: &Path, os: &str) -> Result<LaunchRequest, UpdaterError> {
    let ext = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let path_string = path.to_string_lossy().into_owned();
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .into_owned();
    match os {
        "macos" => match ext.as_str() {
            "dmg" | "pkg" => Ok(LaunchRequest {
                program: "/usr/bin/open".to_owned(),
                args: vec![path_string],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        "windows" => match ext.as_str() {
            "exe" => Ok(LaunchRequest {
                program: path_string,
                args: Vec::new(),
                make_executable: false,
            }),
            "msi" => Ok(LaunchRequest {
                program: "msiexec".to_owned(),
                args: vec!["/i".to_owned(), path_string],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        "linux" => match ext.as_str() {
            "appimage" => Ok(LaunchRequest {
                program: path_string,
                args: Vec::new(),
                make_executable: true,
            }),
            "deb" | "rpm" => Ok(LaunchRequest {
                program: "xdg-open".to_owned(),
                args: vec![parent],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        _ => Err(unsupported_package(path, os)),
    }
}

fn unsupported_package(path: &Path, os: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!(
        "unsupported installer package `{}` on {os}",
        path.display()
    ))
}

/// Accepts a single path segment and rejects traversal or separator characters.
pub fn sanitize_artifact_filename(name: &str) -> Result<String, UpdaterError> {
    let trimmed = name.trim();
    let unsafe_name = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.len() > 180
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(|ch| ch.is_control());
    if unsafe_name {
        return Err(unsafe_filename(name));
    }
    Ok(trimmed.to_owned())
}

fn artifact_filename(raw_url: &str) -> Result<String, UpdaterError> {
    let path = release_path(raw_url);
    let decoded = percent_decode(&path);
    let traverses = decoded.chars().any(|ch| ch.is_control())
        || decoded.contains('\\')
        || decoded
            .split('/')
            .any(|segment| segment == ".." || segment.contains(".."));
    if traverses {
        return Err(unsafe_filename(raw_url));
    }
    let name = decoded
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or("");
    sanitize_artifact_filename(name).map_err(|_| unsafe_filename(raw_url))
}

fn release_path(raw: &str) -> String {
    let without_suffix = raw.split(['?', '#']).next().unwrap_or(raw);
    let Some(rest) = without_suffix.split("://").nth(1) else {
        return without_suffix.to_owned();
    };
    match rest.find('/') {
        Some(index) => rest[index..].to_owned(),
        None => String::new(),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push((high << 4) | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn unsafe_filename(raw: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!("refusing unsafe update filename `{raw}`"))
}

fn install_io(err: std::io::Error) -> UpdaterError {
    UpdaterError::InstallFailed(err.to_string())
}

fn write_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf, UpdaterError> {
    fs::create_dir_all(dir).map_err(install_io)?;
    let dest = dir.join(file_name);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(".{file_name}.{}.{nanos:x}.tmp", std::process::id()));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    if dest.exists()
        && let Err(err) = fs::remove_file(&dest)
    {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    Ok(dest)
}

fn make_executable(path: &Path) -> Result<(), UpdaterError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).map_err(install_io)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(install_io)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

fn spawn_launch(plan: &LaunchRequest) -> Result<(), UpdaterError> {
    let mut child = std::process::Command::new(&plan.program)
        .args(&plan.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to launch {}: {err}", plan.program))
        })?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Writes a verified package under the Spark update cache and launches it.
///
/// `dry_run` still writes and, on Linux AppImages, marks the file executable,
/// but records [`LaunchRequest`] instead of spawning a process.
pub struct SparkPackageInstaller {
    root: Option<PathBuf>,
    dry_run: bool,
    launches: Mutex<Vec<LaunchRequest>>,
}

impl SparkPackageInstaller {
    /// Installs into `dirs::cache_dir()/spark/updates/<version>/` and launches.
    pub fn system() -> Self {
        Self {
            root: None,
            dry_run: false,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Writes into `install_dir/<version>/` and does not spawn the installer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn dry_run(install_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(install_dir.into()),
            dry_run: true,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Launch plans captured while `dry_run` is set.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn launches(&self) -> Vec<LaunchRequest> {
        lock_mutex(&self.launches).clone()
    }

    fn version_dir(&self, version: &str) -> Result<PathBuf, UpdaterError> {
        let root = match &self.root {
            Some(root) => root.clone(),
            None => dirs::cache_dir()
                .ok_or_else(|| {
                    UpdaterError::InstallFailed("cache directory is unavailable".to_owned())
                })?
                .join("spark")
                .join("updates"),
        };
        Ok(root.join(version))
    }
}

impl UpdateInstaller for SparkPackageInstaller {
    fn install_package(
        &self,
        update: &AvailableUpdate,
        artifact_bytes: &[u8],
    ) -> Result<(), UpdaterError> {
        let file_name = artifact_filename(&update.release.url)?;
        let version_dir = self.version_dir(&update.target_version.to_string())?;
        let path = write_atomic(&version_dir, &file_name, artifact_bytes)?;
        let plan = plan_package_launch(&path, std::env::consts::OS)?;
        if plan.make_executable {
            make_executable(&path)?;
        }
        if self.dry_run {
            lock_mutex(&self.launches).push(plan);
            return Ok(());
        }
        spawn_launch(&plan)
    }
}

fn progress_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let percent = downloaded.saturating_mul(100) / total;
    u8::try_from(percent.min(100)).unwrap_or(100)
}

/// Snapshot emitted to the UI whenever an update changes state.
///
/// `status` is one of `idle`, `checking`, `up_to_date`, `available`,
/// `downloading`, `verified`, `installed`, or `error`.
///
/// `Default` is implemented by hand so a fresh snapshot reports the running
/// package version instead of an empty string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SparkUpdateState {
    pub status: String,
    pub current_version: String,
    pub available_version: String,
    pub release_notes: String,
    pub progress_percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub message: String,
    pub used_differential: bool,
}

impl Default for SparkUpdateState {
    fn default() -> Self {
        Self {
            status: "idle".to_owned(),
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            available_version: String::new(),
            release_notes: String::new(),
            progress_percent: 0,
            downloaded_bytes: 0,
            total_bytes: 0,
            message: String::new(),
            used_differential: false,
        }
    }
}

struct UpdateHub {
    state: Mutex<SparkUpdateState>,
    pending: Mutex<Option<AvailableUpdate>>,
    app_handle: Mutex<Option<AppHandle>>,
    baseline_override: Mutex<Option<Vec<u8>>>,
}

impl UpdateHub {
    fn new(app_handle: Option<AppHandle>) -> Self {
        Self {
            state: Mutex::new(SparkUpdateState::default()),
            pending: Mutex::new(None),
            app_handle: Mutex::new(app_handle),
            baseline_override: Mutex::new(None),
        }
    }

    fn snapshot(&self) -> SparkUpdateState {
        lock_mutex(&self.state).clone()
    }

    fn publish(&self, mutate: impl FnOnce(&mut SparkUpdateState)) {
        let snapshot = {
            let mut state = lock_mutex(&self.state);
            mutate(&mut state);
            state.clone()
        };
        self.emit(&snapshot);
    }

    fn emit(&self, state: &SparkUpdateState) {
        let attached = lock_mutex(&self.app_handle).clone();
        let Some(handle) = attached.or_else(crate::runtime_bridge::current_app_handle) else {
            return;
        };
        let Ok(payload) = serde_json::to_string(state) else {
            return;
        };
        let _ = handle.emit_plugin_event("spark-updater", "state-changed", payload);
    }

    fn mark_up_to_date(&self) {
        *lock_mutex(&self.pending) = None;
        self.publish(|state| {
            state.status = "up_to_date".to_owned();
            state.available_version.clear();
            state.release_notes.clear();
            state.progress_percent = 0;
            state.downloaded_bytes = 0;
            state.total_bytes = 0;
            state.used_differential = false;
            state.message = "Up to date".to_owned();
        });
    }

    fn note_install_summary(&self, summary: &InstallSummary) {
        let differential = summary.used_differential;
        let downloaded = summary.downloaded_bytes;
        let total = summary.total_bytes;
        self.publish(|state| {
            state.status = "installed".to_owned();
            state.used_differential = differential;
            state.downloaded_bytes = downloaded;
            state.total_bytes = total;
            state.progress_percent = 100;
            state.message = if differential {
                "Installed a differential update".to_owned()
            } else {
                "Installed update".to_owned()
            };
        });
    }

    fn baseline_bytes(&self) -> Option<Vec<u8>> {
        if let Some(bytes) = lock_mutex(&self.baseline_override).clone() {
            return Some(bytes);
        }
        read_executable_baseline()
    }
}

fn read_executable_baseline() -> Option<Vec<u8>> {
    let path = std::env::current_exe().ok()?;
    let length = fs::metadata(&path).ok()?.len();
    if length == 0 || length > draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES {
        return None;
    }
    fs::read(path).ok()
}

struct HubListener {
    hub: Arc<UpdateHub>,
}

impl UpdateListener for HubListener {
    fn on_checking(&self, endpoint: &Url) {
        let endpoint = endpoint.to_string();
        self.hub.publish(|state| {
            state.status = "checking".to_owned();
            state.message = format!("Checking {endpoint}");
            state.progress_percent = 0;
            state.downloaded_bytes = 0;
            state.total_bytes = 0;
            state.used_differential = false;
        });
    }

    fn on_available(&self, update: &AvailableUpdate) {
        *lock_mutex(&self.hub.pending) = Some(update.clone());
        let version = update.target_version.to_string();
        let notes = update.notes.clone();
        self.hub.publish(|state| {
            state.status = "available".to_owned();
            state.available_version = version.clone();
            state.release_notes = notes;
            state.message = format!("Update {version} is available");
        });
    }

    fn on_progress(&self, progress: UpdateProgress) {
        self.hub.publish(|state| {
            state.status = "downloading".to_owned();
            state.downloaded_bytes = progress.downloaded_bytes;
            state.total_bytes = progress.total_bytes;
            state.progress_percent =
                progress_percent(progress.downloaded_bytes, progress.total_bytes);
            state.message = "Downloading update".to_owned();
        });
    }

    fn on_verified(&self, _update: &AvailableUpdate, sha256: &str) {
        let sha256 = sha256.to_owned();
        self.hub.publish(|state| {
            state.status = "verified".to_owned();
            state.progress_percent = 100;
            state.message = format!("Verified SHA-256 {sha256}");
        });
    }

    fn on_installed(&self, _update: &AvailableUpdate) {
        self.hub.publish(|state| {
            state.status = "installed".to_owned();
            state.progress_percent = 100;
            state.message = "Update installed".to_owned();
        });
    }

    fn on_error(&self, error: &UpdaterError) {
        let message = error.to_string();
        self.hub.publish(|state| {
            state.status = "error".to_owned();
            state.message = message;
        });
    }
}

enum PendingUpdate {
    Ready(Box<AvailableUpdate>),
    Finished,
}

fn pending_or_check(engine: &UpdaterEngine, hub: &UpdateHub) -> PendingUpdate {
    if let Some(update) = lock_mutex(&hub.pending).clone() {
        return PendingUpdate::Ready(Box::new(update));
    }
    match engine.check_for_update() {
        Ok(UpdateCheckResult::UpToDate { .. }) => {
            hub.mark_up_to_date();
            PendingUpdate::Finished
        }
        Ok(UpdateCheckResult::Available(update)) => PendingUpdate::Ready(update),
        Err(_) => PendingUpdate::Finished,
    }
}

/// Configuration for [`SparkUpdater::with_settings`].
pub struct SparkUpdaterSettings {
    pub manifest_url: String,
    pub allow_insecure_http: bool,
    pub installer: SparkPackageInstaller,
    pub baseline: Option<Vec<u8>>,
    pub app_handle: Option<AppHandle>,
    pub verifying_key: Option<[u8; 32]>,
}

impl SparkUpdaterSettings {
    /// HTTPS-only updater that launches a real installer from the cache directory.
    pub fn production(manifest_url: impl Into<String>) -> Self {
        Self {
            manifest_url: manifest_url.into(),
            allow_insecure_http: false,
            installer: SparkPackageInstaller::system(),
            baseline: None,
            app_handle: None,
            verifying_key: compile_time_verifying_key(),
        }
    }

    /// Loopback-friendly updater that writes into `install_dir` and does not launch.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn insecure_dry_run(
        manifest_url: impl Into<String>,
        install_dir: impl Into<PathBuf>,
        baseline: Option<Vec<u8>>,
    ) -> Self {
        Self {
            manifest_url: manifest_url.into(),
            allow_insecure_http: true,
            installer: SparkPackageInstaller::dry_run(install_dir),
            baseline,
            app_handle: None,
            verifying_key: None,
        }
    }
}

/// Spark facade over [`UpdaterEngine`].
pub struct SparkUpdater {
    engine: Arc<UpdaterEngine>,
    hub: Arc<UpdateHub>,
    #[cfg_attr(not(test), allow(dead_code))]
    installer: Arc<SparkPackageInstaller>,
}

impl SparkUpdater {
    /// Updater for an explicit manifest URL. The default release URL is
    /// [`default_manifest_url`].
    pub fn new(manifest_url: impl Into<String>) -> Result<Self, UpdaterError> {
        Self::with_settings(SparkUpdaterSettings::production(manifest_url))
    }

    /// Updater pointed at [`default_manifest_url`].
    pub fn with_default_manifest() -> Result<Self, UpdaterError> {
        Self::new(default_manifest_url())
    }

    pub fn with_settings(settings: SparkUpdaterSettings) -> Result<Self, UpdaterError> {
        let mut config = UpdaterConfig::new(env!("CARGO_PKG_VERSION"), &settings.manifest_url)?
            .with_platform_key(current_manifest_platform())
            .allow_insecure_http(settings.allow_insecure_http);
        if let Some(key) = settings.verifying_key {
            config = config.with_verifying_key(key);
        }
        config.validate()?;
        let transport = ReqwestUpdateTransport::with_https_only(
            env!("CARGO_PKG_VERSION"),
            !settings.allow_insecure_http,
        )?;
        let hub = Arc::new(UpdateHub::new(settings.app_handle));
        if let Some(baseline) = settings.baseline {
            *lock_mutex(&hub.baseline_override) = Some(baseline);
        }
        let installer = Arc::new(settings.installer);
        let engine = Arc::new(UpdaterEngine::new(
            config,
            Arc::new(transport),
            Arc::clone(&installer) as Arc<dyn UpdateInstaller>,
            Arc::new(HubListener {
                hub: Arc::clone(&hub),
            }),
        ));
        Ok(Self {
            engine,
            hub,
            installer,
        })
    }

    /// Plugin registered from `main` so boot can attach the host [`AppHandle`].
    pub fn plugin(&self) -> UpdaterPlugin {
        UpdaterPlugin::new(Arc::clone(&self.engine))
    }

    pub fn snapshot(&self) -> SparkUpdateState {
        self.hub.snapshot()
    }

    /// Remembers `handle` for `spark-updater` / `state-changed` events.
    pub fn attach_app_handle(&self, handle: AppHandle) {
        *lock_mutex(&self.hub.app_handle) = Some(handle);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn recorded_launches(&self) -> Vec<LaunchRequest> {
        self.installer.launches()
    }

    pub async fn check_for_updates(&self) -> SparkUpdateState {
        let engine = Arc::clone(&self.engine);
        let hub = Arc::clone(&self.hub);
        let joined = tokio::task::spawn_blocking(move || match engine.check_for_update() {
            Ok(UpdateCheckResult::UpToDate { .. }) => hub.mark_up_to_date(),
            Ok(UpdateCheckResult::Available(_)) | Err(_) => {}
        })
        .await;
        if joined.is_err() {
            self.hub.publish(|state| {
                state.status = "error".to_owned();
                state.message = "updater task stopped".to_owned();
            });
        }
        self.snapshot()
    }

    /// Downloads the newest manifest entry, preferring a differential patch
    /// against the current executable when a blockmap is published.
    pub async fn download_and_install_latest(&self) -> SparkUpdateState {
        let engine = Arc::clone(&self.engine);
        let hub = Arc::clone(&self.hub);
        let joined = tokio::task::spawn_blocking(move || {
            let PendingUpdate::Ready(update) = pending_or_check(&engine, &hub) else {
                return;
            };
            let baseline = if update.release.blockmap_url.is_some() {
                hub.baseline_bytes()
            } else {
                None
            };
            if let Ok(summary) =
                engine.download_and_install_differential(&update, baseline.as_deref())
            {
                hub.note_install_summary(&summary);
            }
        })
        .await;
        if joined.is_err() {
            self.hub.publish(|state| {
                state.status = "error".to_owned();
                state.message = "updater task stopped".to_owned();
            });
        }
        self.snapshot()
    }
}

#[derive(Debug)]
struct RejectedReleaseUrl(String);

impl std::fmt::Display for RejectedReleaseUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RejectedReleaseUrl {}

fn compile_time_verifying_key() -> Option<[u8; 32]> {
    option_env!("SPARK_UPDATER_VERIFYING_KEY").and_then(parse_ed25519_verifying_key_hex)
}

fn parse_ed25519_verifying_key_hex(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

fn trusted_release_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "github.com"
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
}

fn release_url_allowed(url: &Url, allow_insecure_http: bool) -> Result<(), String> {
    match url.scheme() {
        "https" => {}
        "http" if allow_insecure_http => {}
        "http" => {
            return Err(format!("refusing insecure URL {url}; HTTPS is required"));
        }
        other => return Err(format!("refusing unsupported URL scheme {other}")),
    }
    if allow_insecure_http {
        return Ok(());
    }
    let Some(host) = url.host_str() else {
        return Err(format!("refusing URL without a host: {url}"));
    };
    if trusted_release_host(host) {
        Ok(())
    } else {
        Err(format!("refusing untrusted update host {host}"))
    }
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use draki_plugin_updater::{
        BlockMap, ChunkerConfig, PlatformRelease, UpdateInstaller, UpdateTransport,
        compute_sha256_hex,
    };
    use draki_runtime::{AppCommand, AppLifecycle, DrakiPlugin, EngineKind};
    use semver::Version;
    use serde_json::json;

    use super::{
        AvailableUpdate, DEFAULT_RELEASE_BASE_URL, LaunchRequest, ReqwestUpdateTransport,
        SparkPackageInstaller, SparkUpdater, SparkUpdaterSettings, current_manifest_platform,
        default_manifest_url, manifest_platform_for, plan_package_launch,
    };

    fn drive<T>(future: impl std::future::Future<Output = T>) -> T {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test tokio runtime");
        runtime.block_on(future)
    }

    struct TempTree {
        path: PathBuf,
    }

    impl TempTree {
        fn new() -> Self {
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

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    struct MockServer {
        base: String,
        user_agents: Arc<Mutex<Vec<String>>>,
        shutdown: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl MockServer {
        fn start(files: HashMap<String, Vec<u8>>) -> Self {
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

        fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base)
        }

        fn user_agents(&self) -> Vec<String> {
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

    fn serve(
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

    fn handle_client(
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
            if collected.windows(4).any(|window| window == b"\r\n\r\n") || collected.len() > 16_384
            {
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

    fn usize_to_u64_test(value: usize) -> u64 {
        u64::try_from(value).unwrap_or(u64::MAX)
    }

    fn parse_range(headers: &[(String, String)]) -> Option<(u64, u64)> {
        let value = headers.iter().find(|(name, _)| name == "range")?.1.as_str();
        let value = value.strip_prefix("bytes=")?;
        let (start, end) = value.split_once('-')?;
        if start.is_empty() || end.is_empty() {
            return None;
        }
        Some((start.parse().ok()?, end.parse().ok()?))
    }

    fn write_response(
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

    fn package_name(stem: &str) -> String {
        let extension = match std::env::consts::OS {
            "windows" => "exe",
            "linux" => "AppImage",
            _ => "dmg",
        };
        format!("{stem}.{extension}")
    }

    fn release_value(
        url: &str,
        sha256: &str,
        size: u64,
        blockmap_url: Option<&str>,
        blockmap_sha256: Option<&str>,
    ) -> serde_json::Value {
        let mut value = json!({
            "url": url,
            "sha256": sha256,
            "size": size,
        });
        if let Some(blockmap_url) = blockmap_url {
            value["blockmap_url"] = json!(blockmap_url);
        }
        if let Some(blockmap_sha256) = blockmap_sha256 {
            value["blockmap_sha256"] = json!(blockmap_sha256);
        }
        value
    }

    fn manifest_bytes(version: &str, notes: &str, release: serde_json::Value) -> Vec<u8> {
        let platform = current_manifest_platform();
        serde_json::to_vec(&json!({
            "version": version,
            "notes": notes,
            "pub_date": "2026-12-31T00:00:00Z",
            "platforms": { platform: release }
        }))
        .expect("manifest json")
    }

    fn assert_spark_user_agent(server: &MockServer) {
        let expected = format!("draki-spark/{}", env!("CARGO_PKG_VERSION"));
        assert!(
            server.user_agents().iter().any(|agent| agent == &expected),
            "expected {expected}, saw {:?}",
            server.user_agents()
        );
    }

    fn deterministic_bytes(len: usize, mut state: u64) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            out.push(state.to_le_bytes()[0]);
        }
        out
    }

    fn sample_update(url: &str, version: &str) -> AvailableUpdate {
        AvailableUpdate {
            current_version: Version::parse("0.1.0").expect("current"),
            target_version: Version::parse(version).expect("target"),
            notes: String::new(),
            pub_date: None,
            platform_key: current_manifest_platform().to_owned(),
            release: PlatformRelease {
                url: url.to_owned(),
                sha256: "ab".repeat(32),
                size: 4,
                blockmap_url: None,
                blockmap_sha256: None,
                signature: None,
                manifest_signature: None,
            },
        }
    }

    #[test]
    fn manifest_url_uses_host_platform_triple() {
        let cases = [
            ("macos", "aarch64", "macos-aarch64"),
            ("macos", "x86_64", "macos-x86_64"),
            ("linux", "x86_64", "linux-x86_64"),
            ("linux", "aarch64", "linux-aarch64"),
            ("windows", "x86_64", "windows-x86_64"),
            ("windows", "aarch64", "windows-aarch64"),
        ];
        for (os, arch, expected) in cases {
            assert_eq!(manifest_platform_for(os, arch), expected);
        }
        assert_eq!(manifest_platform_for("freebsd", "x86_64"), "unknown");
        let platform = current_manifest_platform();
        assert_eq!(
            platform,
            manifest_platform_for(std::env::consts::OS, std::env::consts::ARCH)
        );
        assert_ne!(platform, "unknown");
        let url = default_manifest_url();
        assert_eq!(
            url,
            format!("{DEFAULT_RELEASE_BASE_URL}/update-manifest-{platform}.json")
        );
        assert!(url.starts_with("https://"));

        let updater = SparkUpdater::with_default_manifest().expect("default manifest updater");
        assert_eq!(updater.snapshot().status, "idle");
        assert_eq!(
            updater.snapshot().current_version,
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(DrakiPlugin::name(&updater.plugin()), "updater");

        let transport = ReqwestUpdateTransport::new(env!("CARGO_PKG_VERSION")).expect("transport");
        let error = transport
            .fetch_manifest(&url::Url::parse("http://127.0.0.1/update-manifest.json").expect("url"))
            .expect_err("plaintext URL must be rejected before connect");
        assert!(error.to_string().contains("HTTPS is required"), "{error}");
    }

    #[test]
    fn launch_plans_use_argv_and_never_a_shell() {
        let dmg = plan_package_launch(Path::new("/tmp/Spark.dmg"), "macos").expect("dmg");
        assert_eq!(dmg.program, "/usr/bin/open");
        assert_eq!(dmg.args, vec!["/tmp/Spark.dmg".to_owned()]);
        let pkg = plan_package_launch(Path::new("/tmp/Spark.pkg"), "macos").expect("pkg");
        assert_eq!(pkg.program, "/usr/bin/open");

        let exe = plan_package_launch(Path::new("/tmp/Spark-setup.exe"), "windows").expect("exe");
        assert_eq!(exe.program, "/tmp/Spark-setup.exe");
        assert!(exe.args.is_empty());
        let msi = plan_package_launch(Path::new("/tmp/Spark.msi"), "windows").expect("msi");
        assert_eq!(msi.program, "msiexec");
        assert_eq!(msi.args, vec!["/i".to_owned(), "/tmp/Spark.msi".to_owned()]);

        let appimage =
            plan_package_launch(Path::new("/opt/Spark.AppImage"), "linux").expect("appimage");
        assert!(appimage.make_executable);
        assert_eq!(appimage.program, "/opt/Spark.AppImage");
        assert!(appimage.args.is_empty());
        let deb = plan_package_launch(Path::new("/opt/Spark.deb"), "linux").expect("deb");
        assert_eq!(deb.program, "xdg-open");
        assert_eq!(deb.args, vec!["/opt".to_owned()]);
        let rpm = plan_package_launch(Path::new("/opt/Spark.rpm"), "linux").expect("rpm");
        assert_eq!(rpm.program, "xdg-open");
        assert_eq!(rpm.args, vec!["/opt".to_owned()]);

        for plan in [&dmg, &pkg, &exe, &msi, &appimage, &deb, &rpm] {
            assert_no_shell(plan);
        }
        assert!(plan_package_launch(Path::new("/tmp/Spark.txt"), "macos").is_err());
    }

    fn assert_no_shell(plan: &LaunchRequest) {
        let program = plan.program.to_ascii_lowercase();
        assert!(!program.ends_with("/sh") && !program.ends_with("cmd.exe"));
        assert!(
            plan.args
                .iter()
                .all(|arg| arg != "-c" && arg != "/c" && arg != "/C")
        );
    }

    #[cfg(unix)]
    #[test]
    fn appimage_file_mode_is_executable() {
        use super::make_executable;
        let dir = TempTree::new();
        let path = dir.path().join("Spark.AppImage");
        std::fs::write(&path, b"spark").expect("write");
        make_executable(&path).expect("chmod");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    #[test]
    fn verifying_key_accepts_only_64_hex_chars() {
        let key = super::parse_ed25519_verifying_key_hex(&"ab".repeat(32)).expect("key");
        assert_eq!(key[0], 0xab);
        assert_eq!(key[31], 0xab);
        assert!(super::parse_ed25519_verifying_key_hex("abcd").is_none());
        assert!(super::parse_ed25519_verifying_key_hex(&"zz".repeat(32)).is_none());
        assert!(super::parse_ed25519_verifying_key_hex(&format!(" {}", "ab".repeat(32))).is_some());
        let settings = SparkUpdaterSettings::production(
            "https://github.com/draki-apps/spark/releases/latest/download/manifest.json",
        );
        assert_eq!(settings.verifying_key, super::compile_time_verifying_key());
        assert!(!settings.allow_insecure_http);
    }

    #[test]
    fn release_urls_stay_on_github_hosts_unless_tests_opt_into_http() {
        let trusted = [
            "https://github.com/draki-apps/spark/releases/download/v1/app.json",
            "https://objects.githubusercontent.com/github-production-release-asset/a",
            "https://release-assets.githubusercontent.com/github-production-release-asset/a",
            "https://cdn.githubusercontent.com/a",
        ];
        for raw in trusted {
            let url = url::Url::parse(raw).expect("url");
            assert!(super::release_url_allowed(&url, false).is_ok(), "{raw}");
        }
        let rejected = [
            "https://example.com/Spark.dmg",
            "https://github.com.evil.example/a",
            "https://objects.githubusercontent.com.evil.example/a",
            "http://github.com/draki-apps/spark/releases/a",
            "https://127.0.0.1/manifest.json",
        ];
        for raw in rejected {
            let url = url::Url::parse(raw).expect("url");
            assert!(super::release_url_allowed(&url, false).is_err(), "{raw}");
        }
        let loopback = url::Url::parse("http://127.0.0.1:9/manifest.json").expect("loopback");
        assert!(super::release_url_allowed(&loopback, true).is_ok());
        let plain = url::Url::parse("http://github.com/a").expect("http");
        let error = super::release_url_allowed(&plain, false).expect_err("http");
        assert!(error.contains("HTTPS is required"), "{error}");
    }

    #[test]
    fn mock_server_reports_up_to_date_and_emits_state() {
        let manifest = manifest_bytes(
            env!("CARGO_PKG_VERSION"),
            "already current",
            release_value(
                "https://example.com/Spark.dmg",
                &"ab".repeat(32),
                1,
                None,
                None,
            ),
        );
        let mut files = HashMap::new();
        files.insert("/manifest.json".to_owned(), manifest);
        let server = MockServer::start(files);
        let install_dir = TempTree::new();
        let lifecycle = AppLifecycle::new("Spark", "dev.draki.spark", EngineKind::Gpui);
        let commands = lifecycle.command_receiver();
        let mut settings = SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest.json"),
            install_dir.path(),
            None,
        );
        settings.app_handle = Some(lifecycle.handle());
        let updater = SparkUpdater::with_settings(settings).expect("updater");
        let state = drive(updater.check_for_updates());
        assert_eq!(state.status, "up_to_date");
        assert_eq!(state.current_version, env!("CARGO_PKG_VERSION"));
        assert!(state.available_version.is_empty());
        assert_eq!(state.message, "Up to date");
        assert_spark_user_agent(&server);

        let mut saw_checking = false;
        let mut saw_current = false;
        while let Ok(command) = commands.try_recv() {
            let AppCommand::Plugin(event) = command else {
                continue;
            };
            assert_eq!(event.plugin, "spark-updater");
            assert_eq!(event.kind, "state-changed");
            let parsed: super::SparkUpdateState =
                serde_json::from_str(&event.payload).expect("state json");
            match parsed.status.as_str() {
                "checking" => saw_checking = true,
                "up_to_date" => saw_current = true,
                other => panic!("unexpected status {other}"),
            }
        }
        assert!(saw_checking);
        assert!(saw_current);
    }

    #[test]
    fn mock_server_installs_differential_and_full_packages() {
        use std::io::Cursor;

        let chunker = ChunkerConfig {
            min_size: 4 * 1024,
            avg_size: 8 * 1024,
            max_size: 16 * 1024,
        };
        let baseline = deterministic_bytes(64 * 1024, 0x5A17_0A7E);
        let mut artifact = baseline.clone();
        for byte in &mut artifact[20_000..20_064] {
            *byte ^= 0xa5;
        }
        let map = BlockMap::generate(Cursor::new(artifact.as_slice()), "file", chunker)
            .expect("blockmap");
        let blockmap = map.blockmap.to_gzip_bytes().expect("gzip blockmap");
        let blockmap_sha = compute_sha256_hex(&blockmap);
        let artifact_sha = compute_sha256_hex(&artifact);
        let full = b"spark-full-verified-package".to_vec();
        let full_sha = compute_sha256_hex(&full);
        let diff_name = package_name("Spark-diff");
        let full_name = package_name("Spark-full");
        let mut files = HashMap::new();
        files.insert(format!("/{diff_name}"), artifact.clone());
        files.insert("/Spark-diff.blockmap".to_owned(), blockmap);
        files.insert(format!("/{full_name}"), full.clone());
        files.insert(
            "/manifest-diff.json".to_owned(),
            manifest_bytes(
                "0.2.0",
                "Faster differential updates",
                release_value(
                    &diff_name,
                    &artifact_sha,
                    u64::try_from(artifact.len()).expect("len"),
                    Some("Spark-diff.blockmap"),
                    Some(&blockmap_sha),
                ),
            ),
        );
        files.insert(
            "/manifest-full.json".to_owned(),
            manifest_bytes(
                "0.2.0",
                "Full package",
                release_value(
                    &full_name,
                    &full_sha,
                    u64::try_from(full.len()).expect("len"),
                    None,
                    None,
                ),
            ),
        );
        let server = MockServer::start(files);
        let diff_dir = TempTree::new();
        let full_dir = TempTree::new();

        let diff_updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest-diff.json"),
            diff_dir.path(),
            Some(baseline),
        ))
        .expect("diff updater");
        let diff_state = drive(diff_updater.download_and_install_latest());
        assert_eq!(diff_state.status, "installed", "{}", diff_state.message);
        assert!(
            diff_state.used_differential,
            "expected a differential install, got {}",
            diff_state.message
        );
        assert!(diff_state.downloaded_bytes < diff_state.total_bytes);
        assert_eq!(
            diff_state.total_bytes,
            u64::try_from(artifact.len()).expect("len")
        );
        assert_eq!(diff_state.available_version, "0.2.0");
        assert_eq!(diff_state.release_notes, "Faster differential updates");
        assert_eq!(diff_state.progress_percent, 100);
        let diff_path = diff_dir.path().join("0.2.0").join(&diff_name);
        let installed = std::fs::read(&diff_path).expect("diff package");
        assert_eq!(installed, artifact);
        assert_eq!(compute_sha256_hex(&installed), artifact_sha);
        let launches = diff_updater.recorded_launches();
        assert_eq!(launches.len(), 1);
        assert_no_shell(&launches[0]);
        assert_host_launch(&launches[0], &diff_path);

        let full_updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest-full.json"),
            full_dir.path(),
            None,
        ))
        .expect("full updater");
        let full_state = drive(full_updater.download_and_install_latest());
        assert_eq!(full_state.status, "installed", "{}", full_state.message);
        assert!(
            !full_state.used_differential,
            "full package used a differential path: {}",
            full_state.message
        );
        assert_eq!(
            full_state.downloaded_bytes,
            u64::try_from(full.len()).expect("len")
        );
        assert_eq!(full_state.total_bytes, full_state.downloaded_bytes);
        assert_eq!(full_state.release_notes, "Full package");
        let full_path = full_dir.path().join("0.2.0").join(&full_name);
        let installed_full = std::fs::read(&full_path).expect("full package");
        assert_eq!(installed_full, full);
        assert_eq!(compute_sha256_hex(&installed_full), full_sha);
        assert_spark_user_agent(&server);
    }

    fn assert_host_launch(plan: &LaunchRequest, installed: &Path) {
        let installed = installed.to_string_lossy().into_owned();
        match std::env::consts::OS {
            "macos" => {
                assert_eq!(plan.program, "/usr/bin/open");
                assert_eq!(plan.args, vec![installed]);
            }
            "windows" => {
                assert_eq!(plan.program, installed);
                assert!(plan.args.is_empty());
            }
            "linux" => {
                assert!(plan.make_executable);
                assert_eq!(plan.program, installed);
                assert!(plan.args.is_empty());
            }
            other => panic!("unsupported test host {other}"),
        }
    }

    #[test]
    fn sha256_mismatch_is_rejected_before_install() {
        let bytes = b"correct-bytes".to_vec();
        let mut wrong = compute_sha256_hex(&bytes);
        let flipped = if wrong.ends_with('a') { 'b' } else { 'a' };
        wrong.pop();
        wrong.push(flipped);
        let name = package_name("Spark-bad");
        let mut files = HashMap::new();
        files.insert(format!("/{name}"), bytes.clone());
        files.insert(
            "/manifest.json".to_owned(),
            manifest_bytes(
                "0.2.0",
                "tampered",
                release_value(
                    &name,
                    &wrong,
                    u64::try_from(bytes.len()).expect("len"),
                    None,
                    None,
                ),
            ),
        );
        let server = MockServer::start(files);
        let dir = TempTree::new();
        let updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest.json"),
            dir.path(),
            None,
        ))
        .expect("updater");
        let state = drive(updater.download_and_install_latest());
        assert_eq!(state.status, "error", "{}", state.message);
        assert!(
            state.message.contains("SHA-256") && state.message.contains("mismatch"),
            "{}",
            state.message
        );
        assert!(updater.recorded_launches().is_empty());
        assert_dir_empty(dir.path());
    }

    #[test]
    fn downgrade_is_rejected() {
        let manifest = manifest_bytes(
            "0.0.1",
            "too old",
            release_value(
                "https://example.com/Spark.dmg",
                &"cd".repeat(32),
                4,
                None,
                None,
            ),
        );
        let mut files = HashMap::new();
        files.insert("/manifest.json".to_owned(), manifest);
        let server = MockServer::start(files);
        let install_dir = TempTree::new();
        let updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest.json"),
            install_dir.path(),
            None,
        ))
        .expect("updater");
        let state = drive(updater.check_for_updates());
        assert_eq!(state.status, "error", "{}", state.message);
        assert!(
            state.message.contains("refusing downgrade"),
            "{}",
            state.message
        );
        assert!(state.message.contains(env!("CARGO_PKG_VERSION")));
        assert!(state.message.contains("0.0.1"));
        assert_spark_user_agent(&server);
        assert!(updater.recorded_launches().is_empty());
    }

    #[test]
    fn unsafe_filenames_are_rejected() {
        let dir = TempTree::new();
        let installer = SparkPackageInstaller::dry_run(dir.path());
        let bad_urls = [
            "https://updates.example/releases/%2e%2e%2f%2e%2e%2fsecret.dmg",
            "https://updates.example/releases/..%5c..%5csecret.exe",
            "../secret.dmg",
            "https://updates.example/releases/foo%2f..%2fsecret.dmg",
            "https://updates.example/releases/Spark..dmg",
            "",
            "https://updates.example/releases/%2e%2e",
        ];
        for url in bad_urls {
            let error = installer
                .install_package(&sample_update(url, "0.2.0"), b"nope")
                .expect_err(url);
            assert!(
                error.to_string().contains("unsafe update filename"),
                "{url} -> {error}"
            );
        }
        assert_dir_empty(dir.path());
        let name = package_name("Spark-0.2.0");
        let safe = format!("https://updates.example/releases/{name}");
        installer
            .install_package(&sample_update(&safe, "0.2.0"), b"safe")
            .expect("safe filename installs");
        let installed = std::fs::read(dir.path().join("0.2.0").join(&name)).expect("bytes");
        assert_eq!(installed, b"safe");
        assert!(!dir.path().join("secret.dmg").exists());
        assert_eq!(installer.launches().len(), 1);
        assert_no_shell(&installer.launches()[0]);
    }

    fn assert_dir_empty(path: &Path) {
        let mut entries = std::fs::read_dir(path).expect("read dir");
        assert!(entries.next().is_none(), "directory was not empty");
    }
}
