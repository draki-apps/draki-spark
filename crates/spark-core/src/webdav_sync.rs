//! WebDAV sync for portable Spark settings.
//!
//! Only the JSON files in [`SYNCABLE_CONFIG_FILES`] are bundled. `webdav.json`,
//! SQLite databases, screenshots, and plugin secret stores are never uploaded
//! or restored. Missing allowlisted files are skipped. A present allowlisted
//! file that is not valid JSON is a hard error: a partial snapshot must not
//! replace a good remote copy.
//!
//! `enabled` and `auto_sync` are preferences for the app. Manual push and pull
//! do not consult them.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::future::Future;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

/// Snapshot envelope written to the remote WebDAV file.
pub const SCHEMA_VERSION: u32 = 1;

/// Local file that stores [`WebDavConfig`]. It is never part of a snapshot.
pub const WEBDAV_CONFIG_FILE: &str = "webdav.json";

/// Remote object used when `remote_path` is omitted.
pub const DEFAULT_REMOTE_PATH: &str = "spark/spark-config.json";

/// Portable config files that may be synced. The order is the canonical order.
pub const SYNCABLE_CONFIG_FILES: &[&str] = &[
    "plugins_state.json",
    "hotkey.json",
    "plugin_hotkeys.json",
    "browser_sources.json",
    "snippets.json",
    "quicklinks.json",
    "web_search.json",
    "preferences.json",
    "totp_vault.enc.json",
];

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
const MAX_CONFIG_FILE_BYTES: u64 = 8 * 1024 * 1024;
const PROPFIND_BODY: &[u8] = br#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:displayname/></d:prop></d:propfind>"#;

type Job = Box<dyn FnOnce(&reqwest::Client, &tokio::runtime::Runtime) + Send>;

/// WebDAV account and sync bookkeeping stored in `webdav.json`.
///
/// The password is kept so later syncs can run unattended. On Unix the file is
/// mode `0o600`. [`Debug`] always prints the password as `"[REDACTED]"`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_remote_path")]
    pub remote_path: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub last_sync_ms: Option<i64>,
    #[serde(default)]
    pub last_sync_status: Option<String>,
    #[serde(default)]
    pub last_etag: Option<String>,
}

fn default_remote_path() -> String {
    DEFAULT_REMOTE_PATH.to_string()
}

impl Default for WebDavConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            server_url: String::new(),
            username: String::new(),
            password: String::new(),
            remote_path: default_remote_path(),
            auto_sync: false,
            last_sync_ms: None,
            last_sync_status: None,
            last_etag: None,
        }
    }
}

impl fmt::Debug for WebDavConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebDavConfig")
            .field("enabled", &self.enabled)
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .field("remote_path", &self.remote_path)
            .field("auto_sync", &self.auto_sync)
            .field("last_sync_ms", &self.last_sync_ms)
            .field("last_sync_status", &self.last_sync_status)
            .field("last_etag", &self.last_etag)
            .finish()
    }
}

impl WebDavConfig {
    /// Loads `webdav.json`, or returns [`Default`] when the file is missing or corrupt.
    ///
    /// A corrupt file is left untouched.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let Ok(text) = fs::read_to_string(config_dir.join(WEBDAV_CONFIG_FILE)) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Atomically replaces `webdav.json`. On Unix the temp file and the final
    /// file are both mode `0o600`.
    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        let bytes = encode_pretty(self).context("encode webdav.json")?;
        atomic_write(&config_dir.join(WEBDAV_CONFIG_FILE), &bytes, true).context("save webdav.json")
    }

    fn endpoint(&self) -> anyhow::Result<Endpoint> {
        let server_url = normalize_server_url(&self.server_url)?;
        let remote_path = self.remote_path.trim();
        if remote_path.is_empty() {
            bail!("WebDAV remote path is empty; expected a path like {DEFAULT_REMOTE_PATH}");
        }
        remote_segments(remote_path)?;
        Ok(Endpoint {
            server_url,
            remote_path: remote_path.to_string(),
            username: self.username.clone(),
            password: self.password.clone(),
        })
    }
}

/// Returns true when `name` is an allowlisted config filename and nothing else.
pub fn is_syncable_config_file(name: &str) -> bool {
    is_safe_filename(name) && SYNCABLE_CONFIG_FILES.contains(&name)
}

/// Rejects path traversal, separators, and any name outside [`SYNCABLE_CONFIG_FILES`].
pub fn validate_syncable_filename(name: &str) -> anyhow::Result<()> {
    if !is_safe_filename(name) {
        bail!("rejected unsafe config filename `{name}`");
    }
    if !SYNCABLE_CONFIG_FILES.contains(&name) {
        bail!("`{name}` is not an allowlisted config file and will not be synced");
    }
    Ok(())
}

fn is_safe_filename(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name
            .chars()
            .any(|ch| ch.is_control() || ch == '/' || ch == '\\')
    {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(part)), None) if part == OsStr::new(name)
    )
}

/// Accepts only `http` and `https`, rejects dot-segments and embedded credentials,
/// and returns the URL with a trailing slash.
pub fn normalize_server_url(server_url: &str) -> anyhow::Result<String> {
    let trimmed = server_url.trim();
    if trimmed.is_empty() {
        bail!("WebDAV server URL is empty");
    }
    if trimmed.len() > 2048 {
        bail!("WebDAV server URL is too long");
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch == '\\') {
        bail!("WebDAV server URL contains an illegal character");
    }
    let scheme = trimmed
        .split_once("://")
        .map(|(scheme, _)| scheme)
        .unwrap_or("");
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        bail!("WebDAV server URL must start with http:// or https://");
    }
    if url_has_dot_segment(trimmed) {
        bail!("WebDAV server URL must not contain '.' or '..' path segments");
    }
    let mut url = Url::parse(trimmed).context("WebDAV server URL is invalid")?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("WebDAV server URL must start with http:// or https://");
    }
    if url.host_str().is_none() {
        bail!("WebDAV server URL is missing a host");
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("WebDAV credentials must be stored in username and password, not in the server URL");
    }
    if url.query().is_some() || url.fragment().is_some() {
        bail!("WebDAV server URL must not include a query string or fragment");
    }
    if !url.path().ends_with('/') {
        let mut path = url.path().to_string();
        path.push('/');
        url.set_path(&path);
    }
    Ok(url.to_string())
}

/// Joins `remote_path` onto a normalized server URL. `.` and `..` segments are rejected.
pub fn remote_file_url(server_url: &str, remote_path: &str) -> anyhow::Result<Url> {
    let mut url = normalized_base(server_url)?;
    for segment in remote_segments(remote_path)? {
        append_segment(&mut url, &segment)?;
    }
    Ok(url)
}

fn remote_directory_urls(server_url: &str, remote_path: &str) -> anyhow::Result<Vec<Url>> {
    let segments = remote_segments(remote_path)?;
    if segments.len() <= 1 {
        return Ok(Vec::new());
    }
    let mut url = normalized_base(server_url)?;
    let mut directories = Vec::with_capacity(segments.len() - 1);
    for segment in &segments[..segments.len() - 1] {
        append_segment(&mut url, segment)?;
        directories.push(url.clone());
    }
    Ok(directories)
}

fn normalized_base(server_url: &str) -> anyhow::Result<Url> {
    let text = normalize_server_url(server_url)?;
    Url::parse(&text).context("normalized WebDAV server URL is invalid")
}

fn remote_segments(remote_path: &str) -> anyhow::Result<Vec<String>> {
    let trimmed = remote_path.trim();
    if trimmed.is_empty() {
        bail!("WebDAV remote path is empty; expected a path like {DEFAULT_REMOTE_PATH}");
    }
    if trimmed.len() > 1024 {
        bail!("WebDAV remote path is too long");
    }
    if trimmed.chars().any(|ch| ch.is_control() || ch == '\\') {
        bail!("WebDAV remote path `{trimmed}` contains an illegal character");
    }
    let trimmed = trimmed.trim_matches('/');
    if trimmed.is_empty() {
        bail!("WebDAV remote path is empty; expected a path like {DEFAULT_REMOTE_PATH}");
    }
    let mut segments = Vec::new();
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            bail!("WebDAV remote path `{remote_path}` contains an unsafe segment");
        }
        segments.push(segment.to_string());
    }
    Ok(segments)
}

fn append_segment(url: &mut Url, segment: &str) -> anyhow::Result<()> {
    if segment.is_empty() || segment == "." || segment == ".." || segment.contains('/') {
        bail!("WebDAV remote path contains an unsafe segment");
    }
    let mut segments = url
        .path_segments_mut()
        .map_err(|_| anyhow!("WebDAV server URL cannot be used as a base"))?;
    segments.pop_if_empty();
    segments.push(segment);
    Ok(())
}

fn url_has_dot_segment(raw: &str) -> bool {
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

/// One portable config bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub schema_version: u32,
    pub updated_at_ms: i64,
    pub device_name: String,
    pub files: BTreeMap<String, Value>,
}

/// Reads allowlisted JSON files from `config_dir`.
///
/// Missing files are skipped. Symlinks and non-files are rejected. A file that
/// exists but is not valid JSON returns an error so sync cannot upload a
/// partial bundle over a good remote copy. Files outside
/// [`SYNCABLE_CONFIG_FILES`], including `webdav.json`, are ignored.
pub fn collect_local_snapshot(config_dir: &Path) -> anyhow::Result<ConfigSnapshot> {
    if !config_dir.is_dir() {
        bail!("config directory {} does not exist", config_dir.display());
    }
    let mut files = BTreeMap::new();
    for name in SYNCABLE_CONFIG_FILES {
        let path = config_dir.join(name);
        if matches!(inspect_local_file(&path, name)?, LocalFile::Missing) {
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                bail!("{name} is not valid UTF-8 JSON");
            }
            Err(err) => return Err(err).context(format!("read {name}")),
        };
        let value = serde_json::from_str::<Value>(&text).with_context(|| {
            format!(
                "{name} is not valid JSON; fix or remove it before syncing so a partial snapshot is not uploaded"
            )
        })?;
        files.insert((*name).to_string(), value);
    }
    Ok(ConfigSnapshot {
        schema_version: SCHEMA_VERSION,
        updated_at_ms: unix_now_ms()?,
        device_name: device_name(),
        files,
    })
}

/// Restores a snapshot into `config_dir`.
///
/// Checks `schema_version` and every filename first. Existing allowlisted files
/// are then copied to `.webdav-backup/` so the previous copies can be recovered.
/// Each restored file is pretty-printed JSON with a trailing newline, written
/// via `<name>.tmp` and rename. Local allowlisted files that are absent from
/// the snapshot are left in place. The returned names are sorted.
pub fn apply_snapshot_to_local(
    config_dir: &Path,
    snapshot: &ConfigSnapshot,
) -> anyhow::Result<Vec<String>> {
    if snapshot.schema_version != SCHEMA_VERSION {
        bail!(
            "unsupported config snapshot schema_version {}; expected {SCHEMA_VERSION}",
            snapshot.schema_version
        );
    }
    let mut names = Vec::with_capacity(snapshot.files.len());
    for name in snapshot.files.keys() {
        validate_syncable_filename(name)?;
        names.push(name.clone());
    }
    names.sort();
    backup_allowlisted_files(config_dir)?;
    for name in &names {
        let value = snapshot
            .files
            .get(name)
            .context("validated snapshot file disappeared")?;
        let bytes = encode_pretty(value).with_context(|| format!("encode {name}"))?;
        let private = name.ends_with(".enc.json");
        atomic_write(&config_dir.join(name), &bytes, private)
            .with_context(|| format!("write {name}"))?;
    }
    Ok(names)
}

enum LocalFile {
    Missing,
    File,
}

fn inspect_local_file(path: &Path, name: &str) -> anyhow::Result<LocalFile> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("{name} is a symlink and will not be synced");
        }
        Ok(meta) if meta.is_file() => {
            if meta.len() > MAX_CONFIG_FILE_BYTES {
                bail!("{name} is larger than {MAX_CONFIG_FILE_BYTES} bytes");
            }
            Ok(LocalFile::File)
        }
        Ok(_) => bail!("{name} is not a regular file"),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(LocalFile::Missing),
        Err(err) => Err(err).context(format!("inspect {name}")),
    }
}

fn backup_allowlisted_files(config_dir: &Path) -> anyhow::Result<()> {
    let mut existing = Vec::new();
    for name in SYNCABLE_CONFIG_FILES {
        let source = config_dir.join(name);
        if matches!(inspect_local_file(&source, name)?, LocalFile::File) {
            existing.push(*name);
        }
    }
    let backup_dir = config_dir.join(".webdav-backup");
    fs::create_dir_all(&backup_dir)
        .with_context(|| format!("create backup directory {}", backup_dir.display()))?;
    for name in existing {
        let source = config_dir.join(name);
        let destination = backup_dir.join(name);
        fs::copy(&source, &destination).with_context(|| format!("back up {name}"))?;
    }
    Ok(())
}

/// Result of a successful connectivity probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionReport {
    pub status: u16,
    /// `PROPFIND`, `OPTIONS`, or `HEAD`.
    pub method: String,
    pub message: String,
}

/// Result of a push or pull that changed or confirmed the remote bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncOutcome {
    pub file_count: usize,
    pub files: Vec<String>,
    pub updated_at_ms: i64,
    pub etag: Option<String>,
    pub message: String,
}

struct Endpoint {
    server_url: String,
    remote_path: String,
    username: String,
    password: String,
}

/// Synchronous WebDAV client.
///
/// HTTP runs on a private runtime thread, so these methods can be called from
/// ordinary code or from inside another Tokio runtime. The client speaks
/// HTTP/1.1 with a 15 second timeout and does not follow redirects.
pub struct WebDavClient {
    config: WebDavConfig,
    jobs: Option<Sender<Job>>,
    worker: Option<JoinHandle<()>>,
}

impl fmt::Debug for WebDavClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WebDavClient")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl Drop for WebDavClient {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl WebDavClient {
    /// Starts the background WebDAV worker. The config is not contacted yet.
    pub fn new(config: WebDavConfig) -> anyhow::Result<Self> {
        let (job_tx, job_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("spark-webdav".to_string())
            .spawn(move || worker_loop(job_rx, ready_tx))
            .context("failed to start the WebDAV worker thread")?;
        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                config,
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

    /// Settings this client was constructed with.
    pub fn config(&self) -> &WebDavConfig {
        &self.config
    }

    /// `PROPFIND` with `Depth: 0`. Basic auth is sent when a username or password is set.
    ///
    /// `405` and `501` fall back to `OPTIONS`, then `HEAD`. `200`, `204`, and `207`
    /// are success. `401`, `403`, and `404` are returned as actionable errors.
    pub fn test_connection(&self) -> anyhow::Result<ConnectionReport> {
        let endpoint = self.config.endpoint()?;
        self.execute(move |http| async move { probe_connection(http, endpoint).await })
    }

    /// `MKCOL` for every parent of `remote_path`.
    ///
    /// `200`, `201`, `204`, `405`, `301`, and `302` mean the directory can be used.
    pub fn ensure_remote_dirs(&self) -> anyhow::Result<()> {
        let endpoint = self.config.endpoint()?;
        self.execute(move |http| async move { ensure_remote_dirs_async(&http, &endpoint).await })
    }

    /// Uploads the local allowlisted snapshot. The remote `ETag` is returned when present.
    pub fn push_config(&self, config_dir: &Path) -> anyhow::Result<SyncOutcome> {
        let endpoint = self.config.endpoint()?;
        let snapshot = collect_local_snapshot(config_dir)?;
        self.execute(move |http| async move { push_snapshot(http, endpoint, snapshot).await })
    }

    /// Downloads the remote snapshot and restores it locally.
    ///
    /// HTTP 404 is reported as "No remote config found yet; push first".
    pub fn pull_config(&self, config_dir: &Path) -> anyhow::Result<SyncOutcome> {
        let endpoint = self.config.endpoint()?;
        let (snapshot, etag) =
            self.execute(move |http| async move { download_snapshot(&http, &endpoint).await })?;
        let updated_at_ms = snapshot.updated_at_ms;
        let files = apply_snapshot_to_local(config_dir, &snapshot)?;
        let file_count = files.len();
        Ok(SyncOutcome {
            file_count,
            files,
            updated_at_ms,
            etag,
            message: format!("Pulled {} from WebDAV", files_phrase(file_count)),
        })
    }

    fn execute<T, Make, Fut>(&self, make: Make) -> anyhow::Result<T>
    where
        T: Send + 'static,
        Make: FnOnce(reqwest::Client) -> Fut + Send + 'static,
        Fut: Future<Output = anyhow::Result<T>> + Send + 'static,
    {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let job: Job = Box::new(move |http, runtime| {
            let output = runtime.block_on(make(http.clone()));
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

/// Pushes the local snapshot and records the outcome in `webdav.json`.
///
/// On success, `last_etag` becomes the remote tag. On failure the previous tag
/// is kept and `last_sync_status` starts with `error:`. A corrupt `webdav.json`
/// is never overwritten.
pub fn push_and_record(config_dir: &Path) -> anyhow::Result<SyncOutcome> {
    run_and_record(config_dir, |client, dir| client.push_config(dir))
}

/// Pulls the remote snapshot and records the outcome in `webdav.json`.
pub fn pull_and_record(config_dir: &Path) -> anyhow::Result<SyncOutcome> {
    run_and_record(config_dir, |client, dir| client.pull_config(dir))
}

fn run_and_record(
    config_dir: &Path,
    operation: impl FnOnce(&WebDavClient, &Path) -> anyhow::Result<SyncOutcome>,
) -> anyhow::Result<SyncOutcome> {
    let config = WebDavConfig::load_or_default(config_dir);
    let client = WebDavClient::new(config.clone())?;
    let result = operation(&client, config_dir);
    match record_sync(config_dir, &config, &result) {
        Ok(()) => result,
        Err(record_err) => match result {
            Ok(_) => Err(record_err.context("sync succeeded but webdav.json could not be updated")),
            Err(sync_err) => {
                Err(sync_err.context(format!("also failed to record sync status: {record_err:#}")))
            }
        },
    }
}

fn record_sync(
    config_dir: &Path,
    config: &WebDavConfig,
    result: &anyhow::Result<SyncOutcome>,
) -> anyhow::Result<()> {
    let path = config_dir.join(WEBDAV_CONFIG_FILE);
    if path.exists() {
        let text = fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        serde_json::from_str::<WebDavConfig>(&text).with_context(|| {
            format!(
                "{} is corrupt; refusing to overwrite it while recording sync status",
                path.display()
            )
        })?;
    }
    let mut updated = config.clone();
    updated.last_sync_ms = Some(unix_now_ms()?);
    match result {
        Ok(outcome) => {
            updated.last_sync_status = Some(outcome.message.clone());
            updated.last_etag = outcome.etag.clone();
        }
        Err(err) => updated.last_sync_status = Some(error_status(err)),
    }
    updated.save(config_dir)
}

fn error_status(err: &anyhow::Error) -> String {
    let mut text = format!("{err:#}").replace(['\n', '\r'], " ");
    const MAX: usize = 480;
    if text.chars().count() > MAX {
        text = text.chars().take(MAX).collect();
        text.push_str("...");
    }
    format!("error: {text}")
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

struct DavCall<'a> {
    method: reqwest::Method,
    url: &'a str,
    body: Option<Vec<u8>>,
    content_type: Option<&'a str>,
    extra_headers: &'a [(&'a str, &'a str)],
    action: &'a str,
}

struct DavResponse {
    status: u16,
    etag: Option<String>,
    body: Vec<u8>,
}

fn dav_method(name: &'static [u8]) -> anyhow::Result<reqwest::Method> {
    reqwest::Method::from_bytes(name)
        .with_context(|| format!("invalid HTTP method {}", String::from_utf8_lossy(name)))
}

async fn send_dav(
    http: &reqwest::Client,
    endpoint: &Endpoint,
    call: DavCall<'_>,
) -> anyhow::Result<DavResponse> {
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

async fn probe_connection(
    http: reqwest::Client,
    endpoint: Endpoint,
) -> anyhow::Result<ConnectionReport> {
    let action = "testing the WebDAV connection";
    let response = send_dav(
        &http,
        &endpoint,
        DavCall {
            method: dav_method(b"PROPFIND")?,
            url: &endpoint.server_url,
            body: Some(PROPFIND_BODY.to_vec()),
            content_type: Some("application/xml; charset=utf-8"),
            extra_headers: &[("Depth", "0")],
            action,
        },
    )
    .await?;
    if is_probe_success(response.status) {
        return Ok(ConnectionReport {
            status: response.status,
            method: "PROPFIND".to_string(),
            message: "WebDAV connection succeeded".to_string(),
        });
    }
    if matches!(response.status, 405 | 501) {
        return probe_fallback(&http, &endpoint).await;
    }
    Err(http_status_error(response.status, action))
}

async fn probe_fallback(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<ConnectionReport> {
    let action = "testing the WebDAV connection";
    let options = send_dav(
        http,
        endpoint,
        DavCall {
            method: dav_method(b"OPTIONS")?,
            url: &endpoint.server_url,
            body: None,
            content_type: None,
            extra_headers: &[],
            action,
        },
    )
    .await?;
    if is_probe_success(options.status) {
        return Ok(ConnectionReport {
            status: options.status,
            method: "OPTIONS".to_string(),
            message: "WebDAV connection succeeded (OPTIONS fallback)".to_string(),
        });
    }
    if matches!(options.status, 405 | 501) {
        let head = send_dav(
            http,
            endpoint,
            DavCall {
                method: dav_method(b"HEAD")?,
                url: &endpoint.server_url,
                body: None,
                content_type: None,
                extra_headers: &[],
                action,
            },
        )
        .await?;
        if is_probe_success(head.status) {
            return Ok(ConnectionReport {
                status: head.status,
                method: "HEAD".to_string(),
                message: "WebDAV connection succeeded (HEAD fallback)".to_string(),
            });
        }
        return Err(http_status_error(head.status, action));
    }
    Err(http_status_error(options.status, action))
}

async fn ensure_remote_dirs_async(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<()> {
    for url in remote_directory_urls(&endpoint.server_url, &endpoint.remote_path)? {
        let action = format!("creating remote directory {}", url.path());
        let response = send_dav(
            http,
            endpoint,
            DavCall {
                method: dav_method(b"MKCOL")?,
                url: url.as_str(),
                body: None,
                content_type: None,
                extra_headers: &[],
                action: &action,
            },
        )
        .await?;
        if !is_mkcol_success(response.status) {
            return Err(http_status_error(response.status, &action));
        }
    }
    Ok(())
}

async fn push_snapshot(
    http: reqwest::Client,
    endpoint: Endpoint,
    snapshot: ConfigSnapshot,
) -> anyhow::Result<SyncOutcome> {
    ensure_remote_dirs_async(&http, &endpoint).await?;
    let file_url = remote_file_url(&endpoint.server_url, &endpoint.remote_path)?;
    let body = encode_pretty(&snapshot).context("encode config snapshot")?;
    let response = send_dav(
        &http,
        &endpoint,
        DavCall {
            method: dav_method(b"PUT")?,
            url: file_url.as_str(),
            body: Some(body),
            content_type: Some("application/json; charset=utf-8"),
            extra_headers: &[],
            action: "uploading the config snapshot",
        },
    )
    .await?;
    if !is_write_success(response.status) {
        return Err(http_status_error(
            response.status,
            "uploading the config snapshot",
        ));
    }
    let files: Vec<String> = snapshot.files.keys().cloned().collect();
    let file_count = files.len();
    Ok(SyncOutcome {
        file_count,
        files,
        updated_at_ms: snapshot.updated_at_ms,
        etag: response.etag,
        message: format!("Pushed {} to WebDAV", files_phrase(file_count)),
    })
}

async fn download_snapshot(
    http: &reqwest::Client,
    endpoint: &Endpoint,
) -> anyhow::Result<(ConfigSnapshot, Option<String>)> {
    let file_url = remote_file_url(&endpoint.server_url, &endpoint.remote_path)?;
    let response = send_dav(
        http,
        endpoint,
        DavCall {
            method: dav_method(b"GET")?,
            url: file_url.as_str(),
            body: None,
            content_type: None,
            extra_headers: &[],
            action: "downloading the config snapshot",
        },
    )
    .await?;
    if response.status == 404 {
        bail!("No remote config found yet; push first");
    }
    if !matches!(response.status, 200 | 204) {
        return Err(http_status_error(
            response.status,
            "downloading the config snapshot",
        ));
    }
    let snapshot = serde_json::from_slice::<ConfigSnapshot>(&response.body)
        .context("remote WebDAV config is not a valid Spark config snapshot")?;
    Ok((snapshot, response.etag))
}

fn is_probe_success(status: u16) -> bool {
    matches!(status, 200 | 204 | 207)
}

fn is_mkcol_success(status: u16) -> bool {
    matches!(status, 200 | 201 | 204 | 301 | 302 | 405)
}

fn is_write_success(status: u16) -> bool {
    matches!(status, 200 | 201 | 204)
}

fn http_status_error(status: u16, action: &str) -> anyhow::Error {
    match status {
        401 => {
            anyhow!("Authentication failed while {action}. Check the WebDAV username and password.")
        }
        403 => anyhow!("Forbidden while {action}. This account cannot access the WebDAV resource."),
        404 => {
            anyhow!("Remote URL not found while {action}. Check the server URL and remote path.")
        }
        _ => anyhow!("WebDAV request failed with HTTP {status} while {action}."),
    }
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

fn files_phrase(count: usize) -> String {
    match count {
        1 => "1 config file".to_string(),
        n => format!("{n} config files"),
    }
}

fn encode_pretty(value: &impl Serialize) -> anyhow::Result<Vec<u8>> {
    let mut text = serde_json::to_string_pretty(value).context("encode JSON")?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(text.into_bytes())
}

fn atomic_write(path: &Path, bytes: &[u8], owner_only: bool) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
    }
    let mut temporary_name = path
        .file_name()
        .context("path has no file name")?
        .to_os_string();
    temporary_name.push(".tmp");
    let temporary = path.with_file_name(temporary_name);
    if let Err(err) = write_tmp(&temporary, bytes, owner_only) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if owner_only && let Err(err) = restrict_owner_permissions(&temporary) {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    if let Err(err) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(err).with_context(|| format!("replace {}", path.display()));
    }
    if owner_only {
        restrict_owner_permissions(path)?;
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fsync_dir(parent)?;
    }
    Ok(())
}

fn write_tmp(path: &Path, bytes: &[u8], owner_only: bool) -> anyhow::Result<()> {
    let mut file = open_write(path, owner_only)?;
    file.write_all(bytes)
        .with_context(|| format!("write {}", path.display()))?;
    file.sync_all()
        .with_context(|| format!("sync {}", path.display()))?;
    Ok(())
}

fn open_write(path: &Path, owner_only: bool) -> anyhow::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if owner_only {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = owner_only;
    options
        .open(path)
        .with_context(|| format!("create {}", path.display()))
}

fn restrict_owner_permissions(path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .with_context(|| format!("set owner-only permissions on {}", path.display()))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn fsync_dir(dir: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        let file = File::open(dir).with_context(|| format!("open directory {}", dir.display()))?;
        if let Err(err) = file.sync_all() {
            match err.kind() {
                ErrorKind::InvalidInput | ErrorKind::Unsupported => Ok(()),
                _ => Err(err).context(format!("sync directory {}", dir.display())),
            }
        } else {
            Ok(())
        }
    }
    #[cfg(not(unix))]
    {
        let _ = dir;
        Ok(())
    }
}

fn unix_now_ms() -> anyhow::Result<i64> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before the Unix epoch")?
        .as_millis();
    i64::try_from(millis).context("system clock is too far in the future")
}

fn device_name() -> String {
    env_device_name("SPARK_DEVICE_NAME")
        .or_else(|| env_device_name("HOSTNAME"))
        .or_else(command_device_name)
        .unwrap_or_else(|| "spark".to_string())
}

fn env_device_name(key: &str) -> Option<String> {
    sanitize_device_name(&std::env::var(key).ok()?)
}

fn command_device_name() -> Option<String> {
    let output = std::process::Command::new("hostname").output().ok()?;
    if !output.status.success() {
        return None;
    }
    sanitize_device_name(&String::from_utf8_lossy(&output.stdout))
}

fn sanitize_device_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut name = String::new();
    for ch in trimmed.chars().take(128) {
        if ch.is_control() {
            name.push('_');
        } else {
            name.push(ch);
        }
    }
    Some(name)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::net::SocketAddr;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::*;

    const PASSWORD: &str = "pw-fixture";
    const USERNAME: &str = "nutstore";

    #[test]
    fn allowlist_rejects_secrets_and_traversal() {
        assert_eq!(
            SYNCABLE_CONFIG_FILES,
            [
                "plugins_state.json",
                "hotkey.json",
                "plugin_hotkeys.json",
                "browser_sources.json",
                "snippets.json",
                "quicklinks.json",
                "web_search.json",
                "preferences.json",
                "totp_vault.enc.json",
            ]
        );
        assert!(!SYNCABLE_CONFIG_FILES.contains(&WEBDAV_CONFIG_FILE));
        for name in SYNCABLE_CONFIG_FILES {
            validate_syncable_filename(name).unwrap();
            assert!(is_syncable_config_file(name));
        }
        for name in [
            "webdav.json",
            "secrets.json",
            "../evil.json",
            "..\\evil.json",
            "hotkey.json/../../evil.json",
            "foo/bar.json",
            r"foo\bar.json",
            ".",
            "..",
            "",
            "hotkey.json\0",
        ] {
            let err = validate_syncable_filename(name).unwrap_err().to_string();
            assert!(
                err.contains("rejected unsafe") || err.contains("not an allowlisted"),
                "{name}: {err}"
            );
            assert!(!is_syncable_config_file(name));
        }
    }

    #[test]
    fn load_falls_back_without_rewriting_corrupt_or_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let loaded = WebDavConfig::load_or_default(dir.path());
        assert_eq!(loaded, WebDavConfig::default());
        assert_eq!(loaded.remote_path, DEFAULT_REMOTE_PATH);
        assert!(!loaded.auto_sync);
        assert!(!dir.path().join(WEBDAV_CONFIG_FILE).exists());

        let partial = dir.path().join(WEBDAV_CONFIG_FILE);
        std::fs::write(&partial, "{\"enabled\":true,\"username\":\"ada\"}\n").unwrap();
        let loaded = WebDavConfig::load_or_default(dir.path());
        assert!(loaded.enabled);
        assert_eq!(loaded.username, "ada");
        assert_eq!(loaded.password, "");
        assert_eq!(loaded.remote_path, DEFAULT_REMOTE_PATH);
        assert!(!loaded.auto_sync);

        std::fs::write(&partial, "{not-json").unwrap();
        let loaded = WebDavConfig::load_or_default(dir.path());
        assert_eq!(loaded, WebDavConfig::default());
        assert_eq!(std::fs::read_to_string(&partial).unwrap(), "{not-json");
        assert!(!dir.path().join("webdav.json.tmp").exists());
    }

    #[test]
    fn save_round_trips_and_debug_redacts_password() {
        let dir = tempfile::tempdir().unwrap();
        let config = sample_config("https://dav.jianguoyun.com/dav/", "spark/spark-config.json");
        config.save(dir.path()).unwrap();
        let loaded = WebDavConfig::load_or_default(dir.path());
        assert_eq!(loaded, config);
        let on_disk = std::fs::read_to_string(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap();
        assert!(on_disk.contains(PASSWORD));
        assert!(on_disk.ends_with('\n'));
        assert!(!dir.path().join("webdav.json.tmp").exists());
        assert_redacted(&format!("{loaded:?}"));
        assert_redacted(&format!("{loaded:#?}"));
        let client = WebDavClient::new(loaded).unwrap();
        assert_redacted(&format!("{client:?}"));
        assert_eq!(client.config().username, USERNAME);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
            let loaded_again = WebDavConfig::load_or_default(dir.path());
            assert_eq!(loaded_again.password, PASSWORD);
            let mode_after_load = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode_after_load & 0o777, 0o600);
        }
    }

    #[test]
    fn client_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<WebDavClient>();
        assert_send_sync::<WebDavConfig>();
        assert_send_sync::<ConfigSnapshot>();
    }

    #[test]
    fn urls_are_normalized_and_dot_segments_are_rejected() {
        assert_eq!(
            normalize_server_url("https://dav.jianguoyun.com/dav").unwrap(),
            "https://dav.jianguoyun.com/dav/"
        );
        assert_eq!(
            normalize_server_url("https://dav.jianguoyun.com/dav/").unwrap(),
            "https://dav.jianguoyun.com/dav/"
        );
        assert_eq!(
            normalize_server_url("http://192.168.1.2:5244/dav").unwrap(),
            "http://192.168.1.2:5244/dav/"
        );
        assert_eq!(
            remote_file_url("https://dav.jianguoyun.com/dav", "spark/spark-config.json")
                .unwrap()
                .as_str(),
            "https://dav.jianguoyun.com/dav/spark/spark-config.json"
        );
        assert_eq!(
            remote_file_url("https://dav.jianguoyun.com/dav/", "/apps/spark/config.json")
                .unwrap()
                .as_str(),
            "https://dav.jianguoyun.com/dav/apps/spark/config.json"
        );

        let file_url = normalize_server_url("file:///tmp/dav")
            .unwrap_err()
            .to_string();
        assert!(
            file_url.contains("http://") || file_url.contains("https://"),
            "{file_url}"
        );
        assert!(normalize_server_url("ftp://example.com/dav").is_err());
        assert!(normalize_server_url("https://example.com/dav/../admin/").is_err());
        assert!(normalize_server_url("https://example.com/dav?token=1").is_err());
        assert!(normalize_server_url(r"https://example.com/dav\x").is_err());
        let userinfo = normalize_server_url(&format!("https://user:{PASSWORD}@example.com/dav"))
            .unwrap_err()
            .to_string();
        assert!(!userinfo.contains(PASSWORD), "{userinfo}");
        assert!(remote_file_url("https://dav.example.com/dav/", "spark/../../etc/passwd").is_err());
        assert!(remote_file_url("https://dav.example.com/dav/", r"spark\config.json").is_err());
        assert!(remote_file_url("https://dav.example.com/dav/", "spark//config.json").is_err());
    }

    #[test]
    fn collect_skips_missing_files_and_rejects_invalid_json() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
        std::fs::write(
            dir.path().join(WEBDAV_CONFIG_FILE),
            r#"{"password":"UNIQUE-SECRET-MARKER"}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join("secrets.json"), r#"{"token":"nope"}"#).unwrap();
        std::fs::write(dir.path().join("clipboard.sqlite"), b"sqlite").unwrap();
        std::fs::write(dir.path().join("shot.png"), b"png").unwrap();

        let snapshot = collect_local_snapshot(dir.path()).unwrap();
        assert_eq!(snapshot.schema_version, SCHEMA_VERSION);
        assert!(snapshot.updated_at_ms > 1_700_000_000_000);
        assert!(!snapshot.device_name.is_empty());
        assert!(!snapshot.device_name.contains('\n'));
        assert_eq!(
            snapshot.files.keys().cloned().collect::<Vec<_>>(),
            vec!["hotkey.json".to_string()]
        );
        let encoded = serde_json::to_string(&snapshot).unwrap();
        assert!(!encoded.contains("UNIQUE-SECRET-MARKER"));
        assert!(!encoded.contains("webdav.json"));
        assert!(!encoded.contains("secrets.json"));

        std::fs::write(dir.path().join("preferences.json"), "{").unwrap();
        let err = collect_local_snapshot(dir.path()).unwrap_err().to_string();
        assert!(err.contains("preferences.json"), "{err}");
        assert!(err.contains("not valid JSON"), "{err}");

        let missing = dir.path().join("missing-config");
        let err = collect_local_snapshot(&missing).unwrap_err().to_string();
        assert!(err.contains("does not exist"), "{err}");

        #[cfg(unix)]
        {
            std::fs::remove_file(dir.path().join("preferences.json")).unwrap();
            std::os::unix::fs::symlink("hotkey.json", dir.path().join("snippets.json")).unwrap();
            let err = collect_local_snapshot(dir.path()).unwrap_err().to_string();
            assert!(err.contains("symlink"), "{err}");
        }
    }

    #[test]
    fn apply_rejects_bad_snapshots_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
        std::fs::write(dir.path().join(WEBDAV_CONFIG_FILE), "keep-me").unwrap();

        let mut bad_version = snapshot_with(BTreeMap::from([(
            "hotkey.json".to_string(),
            serde_json::json!({"active_hotkey": "Alt+Space"}),
        )]));
        bad_version.schema_version = 99;
        let err = apply_snapshot_to_local(dir.path(), &bad_version)
            .unwrap_err()
            .to_string();
        assert!(err.contains("schema_version"), "{err}");
        assert!(err.contains("99"), "{err}");
        assert!(err.contains('1'), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
            "{\"old\":true}\n"
        );
        assert!(!dir.path().join(".webdav-backup").exists());

        let mut traversal = BTreeMap::new();
        traversal.insert(
            format!("../spark-evil-{}.json", std::process::id()),
            serde_json::json!({"pwned": true}),
        );
        let marker = traversal.keys().next().unwrap().clone();
        let err = apply_snapshot_to_local(dir.path(), &snapshot_with(traversal))
            .unwrap_err()
            .to_string();
        assert!(err.contains("rejected unsafe"), "{err}");
        let outside_name = marker.trim_start_matches("../");
        assert!(!dir.path().parent().unwrap().join(outside_name).exists());
        assert!(!dir.path().join(".webdav-backup").exists());

        let mut secrets = BTreeMap::new();
        secrets.insert(
            "webdav.json".to_string(),
            serde_json::json!({"password": "nope"}),
        );
        secrets.insert("hotkey.json".to_string(), serde_json::json!({"ok": true}));
        let err = apply_snapshot_to_local(dir.path(), &snapshot_with(secrets))
            .unwrap_err()
            .to_string();
        assert!(err.contains("webdav.json"), "{err}");
        assert!(err.contains("not an allowlisted"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
            "{\"old\":true}\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap(),
            "keep-me"
        );
    }

    #[cfg(unix)]
    #[test]
    fn apply_snapshot_restores_totp_vault_as_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let files = BTreeMap::from([(
            "totp_vault.enc.json".to_string(),
            serde_json::json!({"vault": "secret"}),
        )]);
        let names = apply_snapshot_to_local(dir.path(), &snapshot_with(files)).unwrap();
        assert_eq!(names, vec!["totp_vault.enc.json".to_string()]);
        let path = dir.path().join("totp_vault.enc.json");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("secret"), "{text}");
        assert!(!dir.path().join("totp_vault.enc.json.tmp").exists());
    }

    #[test]
    fn oversized_responses_are_rejected_before_they_are_buffered() {
        let length_server = MockServer::spawn(|_| {
            MockReply::status(200, "OK").with_content_length(MAX_SNAPSHOT_BYTES + 1)
        });
        let dir = tempfile::tempdir().unwrap();
        let client =
            WebDavClient::new(config_for(&length_server, "spark/spark-config.json")).unwrap();
        let err = client.pull_config(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("larger than") && err.contains(&MAX_SNAPSHOT_BYTES.to_string()),
            "{err}"
        );
        assert!(!dir.path().join(".webdav-backup").exists());

        let chunked_server =
            MockServer::spawn(|_| MockReply::status(200, "OK").chunked(MAX_SNAPSHOT_BYTES + 1));
        let client =
            WebDavClient::new(config_for(&chunked_server, "spark/spark-config.json")).unwrap();
        let err = client.pull_config(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("larger than") && err.contains(&MAX_SNAPSHOT_BYTES.to_string()),
            "{err}"
        );
        assert!(err.contains("downloading the config snapshot"), "{err}");
        assert!(!dir.path().join(".webdav-backup").exists());
        assert!(!dir.path().join("hotkey.json").exists());
    }

    #[test]
    fn propfind_multi_status_sends_basic_auth_and_depth() {
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
        let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let report = client.test_connection().unwrap();
        assert_eq!(report.status, 207);
        assert_eq!(report.method, "PROPFIND");
        assert!(report.message.contains("succeeded"));
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "PROPFIND");
        assert!(requests[0].path == "/dav" || requests[0].path == "/dav/");
        assert_eq!(header_value(&requests[0], "depth").as_deref(), Some("0"));
        assert_eq!(
            header_value(&requests[0], "authorization").as_deref(),
            Some(basic_authorization(USERNAME, PASSWORD).as_str())
        );
        let body = String::from_utf8_lossy(&requests[0].body);
        assert!(body.contains("propfind"), "{body}");
    }

    #[test]
    fn propfind_unauthorized_does_not_fall_back() {
        let server = MockServer::spawn(|_| MockReply::status(401, "Unauthorized"));
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let err = client.test_connection().unwrap_err().to_string();
        assert!(err.contains("Authentication failed"), "{err}");
        assert!(!err.contains(PASSWORD), "{err}");
        assert_eq!(methods(&server), vec!["PROPFIND".to_string()]);
    }

    #[test]
    fn propfind_200_and_204_are_success() {
        for status in [200_u16, 204] {
            let server = MockServer::spawn(move |_| MockReply::status(status, "OK"));
            let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
            let report = client.test_connection().unwrap();
            assert_eq!(report.status, status);
            assert_eq!(report.method, "PROPFIND");
        }
    }

    #[test]
    fn forbidden_and_missing_url_are_actionable() {
        for (status, needle) in [(403, "Forbidden"), (404, "Remote URL not found")] {
            let server = MockServer::spawn(move |_| MockReply::status(status, "nope"));
            let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
            let err = client.test_connection().unwrap_err().to_string();
            assert!(err.contains(needle), "{err}");
        }
    }

    #[test]
    fn propfind_405_falls_back_to_options() {
        let server = MockServer::spawn(|request| match request.method.as_str() {
            "PROPFIND" => MockReply::status(405, "Method Not Allowed"),
            "OPTIONS" => MockReply::status(200, "OK"),
            _ => MockReply::status(500, "Internal Server Error"),
        });
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let report = client.test_connection().unwrap();
        assert_eq!(report.method, "OPTIONS");
        assert_eq!(report.status, 200);
        assert_eq!(
            methods(&server),
            vec!["PROPFIND".to_string(), "OPTIONS".to_string()]
        );
    }

    #[test]
    fn propfind_and_options_501_fall_back_to_head() {
        let server = MockServer::spawn(|request| match request.method.as_str() {
            "PROPFIND" | "OPTIONS" => MockReply::status(501, "Not Implemented"),
            "HEAD" => MockReply::status(204, "No Content"),
            _ => MockReply::status(500, "Internal Server Error"),
        });
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let report = client.test_connection().unwrap();
        assert_eq!(report.method, "HEAD");
        assert_eq!(report.status, 204);
        assert_eq!(
            methods(&server),
            vec![
                "PROPFIND".to_string(),
                "OPTIONS".to_string(),
                "HEAD".to_string()
            ]
        );
    }

    #[test]
    fn omits_basic_auth_when_credentials_are_empty() {
        let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
        let mut config = config_for(&server, "spark/spark-config.json");
        config.username.clear();
        config.password.clear();
        let client = WebDavClient::new(config).unwrap();
        client.test_connection().unwrap();
        assert!(header_value(&server.requests()[0], "authorization").is_none());
    }

    #[test]
    fn push_creates_directories_and_puts_allowlisted_bundle() {
        let mkcol_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&mkcol_count);
        let server = MockServer::spawn(move |request| match request.method.as_str() {
            "MKCOL" => {
                let seen = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if seen == 0 {
                    MockReply::status(301, "Moved Permanently")
                } else {
                    MockReply::status(405, "Method Not Allowed")
                }
            }
            "PUT" => MockReply::status(201, "Created").with_header("ETag", "\"push-etag\""),
            _ => MockReply::status(500, "Internal Server Error"),
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("preferences.json"),
            "{\"theme\":\"light\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("hotkey.json"),
            "{\"active_hotkey\":\"Alt+Space\"}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("snippets.json"), "{\"items\":[]}\n").unwrap();
        std::fs::write(dir.path().join("clipboard.sqlite"), b"sqlite").unwrap();
        let mut config = config_for(&server, "team/spark/spark-config.json");
        config.last_etag = Some("previous-etag".to_string());
        config.save(dir.path()).unwrap();
        std::fs::write(
            dir.path().join("secrets.json"),
            r#"{"token":"UNIQUE-SECRET-MARKER"}"#,
        )
        .unwrap();

        let outcome = push_and_record(dir.path()).unwrap();
        assert_eq!(outcome.file_count, 3);
        assert_eq!(outcome.files.len(), 3);
        assert_eq!(
            outcome.files,
            vec![
                "hotkey.json".to_string(),
                "preferences.json".to_string(),
                "snippets.json".to_string()
            ]
        );
        assert_eq!(outcome.etag.as_deref(), Some("\"push-etag\""));
        assert!(outcome.message.contains("Pushed"));
        assert!(outcome.message.contains("3 config files"));
        assert_eq!(
            methods(&server),
            vec!["MKCOL".to_string(), "MKCOL".to_string(), "PUT".to_string()]
        );
        let requests = server.requests();
        assert_eq!(requests[0].path, "/dav/team");
        assert_eq!(requests[1].path, "/dav/team/spark");
        assert_eq!(requests[2].path, "/dav/team/spark/spark-config.json");
        assert_eq!(
            header_value(&requests[2], "authorization").as_deref(),
            Some(basic_authorization(USERNAME, PASSWORD).as_str())
        );
        let content_type = header_value(&requests[2], "content-type").unwrap();
        assert!(content_type.contains("application/json"), "{content_type}");
        let body = String::from_utf8(requests[2].body.clone()).unwrap();
        assert!(body.ends_with('\n'));
        let bundle: ConfigSnapshot = serde_json::from_str(&body).unwrap();
        assert_eq!(bundle.schema_version, 1);
        assert!(bundle.files.contains_key("hotkey.json"));
        assert!(bundle.files.contains_key("preferences.json"));
        assert!(bundle.files.contains_key("snippets.json"));
        assert!(!bundle.files.contains_key("webdav.json"));
        assert!(!body.contains("webdav.json"), "{body}");
        assert!(!body.contains(PASSWORD), "{body}");
        assert!(!body.contains("UNIQUE-SECRET-MARKER"), "{body}");
        assert!(!body.contains("clipboard.sqlite"), "{body}");
        let hotkey_at = body.find("\"hotkey.json\"").unwrap();
        let preferences_at = body.find("\"preferences.json\"").unwrap();
        assert!(hotkey_at < preferences_at);

        let saved = WebDavConfig::load_or_default(dir.path());
        assert_eq!(saved.password, PASSWORD);
        assert_eq!(saved.last_etag.as_deref(), Some("\"push-etag\""));
        assert!(saved.last_sync_status.unwrap().contains("Pushed"));
        assert!(saved.last_sync_ms.unwrap() > 1_700_000_000_000);
    }

    #[test]
    fn push_of_a_root_file_does_not_mkcol() {
        let server = MockServer::spawn(|request| match request.method.as_str() {
            "PUT" => MockReply::status(204, "No Content"),
            _ => MockReply::status(500, "Internal Server Error"),
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
        let client = WebDavClient::new(config_for(&server, "spark-config.json")).unwrap();
        let outcome = client.push_config(dir.path()).unwrap();
        assert_eq!(outcome.files, vec!["hotkey.json".to_string()]);
        assert_eq!(methods(&server), vec!["PUT".to_string()]);
        assert_eq!(server.requests()[0].path, "/dav/spark-config.json");
    }

    #[test]
    fn failed_push_records_status_without_replacing_etag() {
        let server = MockServer::spawn(|_| MockReply::status(401, "Unauthorized"));
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
        let mut config = config_for(&server, "team/spark/spark-config.json");
        config.last_etag = Some("previous-etag".to_string());
        config.save(dir.path()).unwrap();
        let err = push_and_record(dir.path()).unwrap_err().to_string();
        assert!(err.contains("Authentication failed"), "{err}");
        let saved = WebDavConfig::load_or_default(dir.path());
        assert_eq!(saved.password, PASSWORD);
        assert_eq!(saved.last_etag.as_deref(), Some("previous-etag"));
        let status = saved.last_sync_status.unwrap();
        assert!(status.starts_with("error:"), "{status}");
        assert!(status.contains("Authentication failed"), "{status}");
        assert!(saved.last_sync_ms.is_some());
        assert_eq!(methods(&server), vec!["MKCOL".to_string()]);
    }

    #[test]
    fn pull_restores_files_and_keeps_a_backup() {
        let snapshot = serde_json::json!({
            "schema_version": 1,
            "updated_at_ms": 1_700_000_000_123_i64,
            "device_name": "other-mac",
            "files": {
                "preferences.json": {"theme": "dark"},
                "hotkey.json": {"active_hotkey": "Alt+Space"}
            }
        });
        let body = serde_json::to_vec(&snapshot).unwrap();
        let server = MockServer::spawn(move |request| {
            assert_eq!(request.method, "GET");
            MockReply::status(200, "OK")
                .with_header("ETag", "\"pull-etag\"")
                .with_body(body.clone())
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("hotkey.json"),
            "{\"active_hotkey\":\"Cmd+Space\"}\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("preferences.json"),
            "{\"theme\":\"light\"}\n",
        )
        .unwrap();
        std::fs::write(dir.path().join("snippets.json"), "{\"kept\":true}\n").unwrap();
        config_for(&server, "spark/spark-config.json")
            .save(dir.path())
            .unwrap();

        let outcome = pull_and_record(dir.path()).unwrap();
        assert_eq!(
            outcome.files,
            vec!["hotkey.json".to_string(), "preferences.json".to_string()]
        );
        assert_eq!(outcome.file_count, 2);
        assert_eq!(outcome.updated_at_ms, 1_700_000_000_123);
        assert_eq!(outcome.etag.as_deref(), Some("\"pull-etag\""));
        assert!(outcome.message.contains("Pulled"));
        assert_eq!(server.requests()[0].path, "/dav/spark/spark-config.json");

        let hotkey = std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap();
        assert!(hotkey.ends_with('\n'));
        assert!(!hotkey.ends_with("\n\n"));
        assert!(hotkey.contains('\n'));
        let hotkey_value: serde_json::Value = serde_json::from_str(&hotkey).unwrap();
        assert_eq!(hotkey_value["active_hotkey"], "Alt+Space");
        let preferences = std::fs::read_to_string(dir.path().join("preferences.json")).unwrap();
        assert!(preferences.ends_with('\n'));
        let preferences_value: serde_json::Value = serde_json::from_str(&preferences).unwrap();
        assert_eq!(preferences_value["theme"], "dark");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("snippets.json")).unwrap(),
            "{\"kept\":true}\n"
        );
        assert!(!dir.path().join("hotkey.json.tmp").exists());
        assert!(!dir.path().join("preferences.json.tmp").exists());

        let backup = dir.path().join(".webdav-backup");
        assert_eq!(
            std::fs::read_to_string(backup.join("hotkey.json")).unwrap(),
            "{\"active_hotkey\":\"Cmd+Space\"}\n"
        );
        assert_eq!(
            std::fs::read_to_string(backup.join("preferences.json")).unwrap(),
            "{\"theme\":\"light\"}\n"
        );
        assert_eq!(
            std::fs::read_to_string(backup.join("snippets.json")).unwrap(),
            "{\"kept\":true}\n"
        );
        assert!(!backup.join(WEBDAV_CONFIG_FILE).exists());

        let saved = WebDavConfig::load_or_default(dir.path());
        assert_eq!(saved.password, PASSWORD);
        assert_eq!(saved.last_etag.as_deref(), Some("\"pull-etag\""));
        assert!(saved.last_sync_status.unwrap().contains("Pulled"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn pull_404_has_a_clear_message_and_records_it() {
        let server = MockServer::spawn(|_| MockReply::status(404, "Not Found"));
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
        config_for(&server, "spark/spark-config.json")
            .save(dir.path())
            .unwrap();
        let err = pull_and_record(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("No remote config found yet; push first"),
            "{err}"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
            "{\"old\":true}\n"
        );
        assert!(!dir.path().join(".webdav-backup").exists());
        let saved = WebDavConfig::load_or_default(dir.path());
        assert!(
            saved
                .last_sync_status
                .unwrap()
                .contains("No remote config found yet; push first")
        );
    }

    #[test]
    fn pull_rejects_an_unsupported_schema_without_touching_local_files() {
        let body = serde_json::to_vec(&serde_json::json!({
            "schema_version": 99,
            "updated_at_ms": 5,
            "device_name": "other",
            "files": {"hotkey.json": {"active_hotkey": "Alt+Space"}}
        }))
        .unwrap();
        let server =
            MockServer::spawn(move |_| MockReply::status(200, "OK").with_body(body.clone()));
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let err = client.pull_config(dir.path()).unwrap_err().to_string();
        assert!(err.contains("schema_version"), "{err}");
        assert!(err.contains("99"), "{err}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
            "{\"old\":true}\n"
        );
        assert!(!dir.path().join(".webdav-backup").exists());
    }

    #[test]
    fn unsafe_urls_and_remote_paths_never_hit_the_network() {
        let server = MockServer::spawn(|_| MockReply::status(500, "should not be called"));
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();

        let mut file_config = config_for(&server, "spark/spark-config.json");
        file_config.server_url = "file:///tmp/dav".to_string();
        let client = WebDavClient::new(file_config).unwrap();
        let err = client.push_config(dir.path()).unwrap_err().to_string();
        assert!(err.contains("http://") || err.contains("https://"), "{err}");

        let client = WebDavClient::new(config_for(&server, "../secret.json")).unwrap();
        let err = client.pull_config(dir.path()).unwrap_err().to_string();
        assert!(err.contains("unsafe") || err.contains(".."), "{err}");
        assert!(server.requests().is_empty());
    }

    #[test]
    fn connection_and_tls_failures_are_actionable() {
        let config = WebDavConfig {
            server_url: "http://127.0.0.1:1/dav/".to_string(),
            username: USERNAME.to_string(),
            password: PASSWORD.to_string(),
            ..WebDavConfig::default()
        };
        let err = WebDavClient::new(config)
            .unwrap()
            .test_connection()
            .unwrap_err()
            .to_string();
        assert!(err.contains("Could not connect"), "{err}");
        assert!(!err.contains(PASSWORD), "{err}");

        let server = MockServer::spawn(|_| MockReply::status(200, "OK"));
        let mut config = config_for(&server, "spark/spark-config.json");
        config.server_url = format!("https://127.0.0.1:{}/dav/", server.addr.port());
        let err = WebDavClient::new(config)
            .unwrap()
            .test_connection()
            .unwrap_err()
            .to_string();
        assert!(err.contains("TLS error"), "{err}");
        assert!(!err.contains(PASSWORD), "{err}");
    }

    #[test]
    fn sync_methods_work_inside_an_existing_runtime() {
        let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
        let config = config_for(&server, "spark/spark-config.json");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let client = WebDavClient::new(config).unwrap();
            let report = client.test_connection().unwrap();
            assert_eq!(report.status, 207);
            assert_eq!(report.method, "PROPFIND");
        });
    }

    fn assert_redacted(rendered: &str) {
        assert!(rendered.contains("[REDACTED]"), "{rendered}");
        assert!(!rendered.contains(PASSWORD), "{rendered}");
    }

    fn sample_config(server_url: &str, remote_path: &str) -> WebDavConfig {
        WebDavConfig {
            enabled: true,
            server_url: server_url.to_string(),
            username: USERNAME.to_string(),
            password: PASSWORD.to_string(),
            remote_path: remote_path.to_string(),
            auto_sync: true,
            last_sync_ms: Some(42),
            last_sync_status: Some("ok".to_string()),
            last_etag: Some("\"abc\"".to_string()),
        }
    }

    fn config_for(server: &MockServer, remote_path: &str) -> WebDavConfig {
        WebDavConfig {
            enabled: true,
            server_url: format!("http://127.0.0.1:{}/dav/", server.addr.port()),
            username: USERNAME.to_string(),
            password: PASSWORD.to_string(),
            remote_path: remote_path.to_string(),
            ..WebDavConfig::default()
        }
    }

    fn snapshot_with(files: BTreeMap<String, serde_json::Value>) -> ConfigSnapshot {
        ConfigSnapshot {
            schema_version: SCHEMA_VERSION,
            updated_at_ms: 1_700_000_000_000,
            device_name: "test".to_string(),
            files,
        }
    }

    fn methods(server: &MockServer) -> Vec<String> {
        server
            .requests()
            .into_iter()
            .map(|request| request.method)
            .collect()
    }

    fn header_value(request: &CapturedRequest, name: &str) -> Option<String> {
        request
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    fn basic_authorization(username: &str, password: &str) -> String {
        format!(
            "Basic {}",
            base64_encode(format!("{username}:{password}").as_bytes())
        )
    }

    fn base64_encode(input: &[u8]) -> String {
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
    struct CapturedRequest {
        method: String,
        path: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    struct MockReply {
        status: u16,
        reason: &'static str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
        content_length: Option<usize>,
        chunked_len: Option<usize>,
    }

    impl MockReply {
        fn status(status: u16, reason: &'static str) -> Self {
            Self {
                status,
                reason,
                headers: Vec::new(),
                body: Vec::new(),
                content_length: None,
                chunked_len: None,
            }
        }

        fn with_header(mut self, name: &str, value: &str) -> Self {
            self.headers.push((name.to_string(), value.to_string()));
            self
        }

        fn with_body(mut self, body: impl Into<Vec<u8>>) -> Self {
            self.body = body.into();
            self
        }

        fn with_content_length(mut self, len: usize) -> Self {
            self.content_length = Some(len);
            self
        }

        fn chunked(mut self, len: usize) -> Self {
            self.chunked_len = Some(len);
            self
        }
    }

    struct MockServer {
        addr: SocketAddr,
        shutdown: Option<tokio::sync::oneshot::Sender<()>>,
        handle: Option<JoinHandle<()>>,
        log: Arc<Mutex<Vec<CapturedRequest>>>,
    }

    impl MockServer {
        fn spawn<F>(handler: F) -> Self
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

        fn requests(&self) -> Vec<CapturedRequest> {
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
}
