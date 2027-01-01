use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::{Component, Path};

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use url::Url;

use super::fsutil::{atomic_write, encode_pretty};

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

    pub(super) fn endpoint(&self) -> anyhow::Result<Endpoint> {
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

pub(super) fn remote_directory_urls(
    server_url: &str,
    remote_path: &str,
) -> anyhow::Result<Vec<Url>> {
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

pub(super) struct Endpoint {
    pub(super) server_url: String,
    pub(super) remote_path: String,
    pub(super) username: String,
    pub(super) password: String,
}
