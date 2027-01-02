use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::path::{Component, Path};
use std::sync::Mutex;

use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use url::Url;

use super::fsutil::{atomic_write, encode_pretty};
use super::http::{check_http_scheme_policy, url_has_dot_segment};

pub const SCHEMA_VERSION: u32 = 1;
pub const WEBDAV_CONFIG_FILE: &str = "webdav.json";
pub const DEFAULT_REMOTE_PATH: &str = "spark/spark-config.json";
pub const WEBDAV_SECRET_SERVICE: &str = "dev.draki.spark.core";
pub const WEBDAV_SECRET_ACCOUNT: &str = "webdav_password";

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

/// Injectable secret store for the WebDAV password so callers and tests never touch OS FFI directly.
pub trait WebDavSecretStore {
    fn get_password(&self) -> anyhow::Result<Option<String>>;
    fn set_password(&self, password: &str) -> anyhow::Result<()>;
    fn delete_password(&self) -> anyhow::Result<()>;
}

/// Hermetic in-memory [`WebDavSecretStore`] for unit tests that must never touch OS keychains.
#[derive(Debug, Default)]
pub struct MemoryWebDavSecretStore {
    password: Mutex<Option<String>>,
}

impl MemoryWebDavSecretStore {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn with_password(password: impl Into<String>) -> Self {
        Self {
            password: Mutex::new(Some(password.into())),
        }
    }
    pub fn peek(&self) -> Option<String> {
        self.password
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl WebDavSecretStore for MemoryWebDavSecretStore {
    fn get_password(&self) -> anyhow::Result<Option<String>> {
        Ok(self.peek())
    }
    fn set_password(&self, password: &str) -> anyhow::Result<()> {
        *self
            .password
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(password.to_owned());
        Ok(())
    }
    fn delete_password(&self) -> anyhow::Result<()> {
        *self
            .password
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        Ok(())
    }
}

/// WebDAV account and sync bookkeeping stored in `webdav.json` (password stored in OS Keychain).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing)]
    pub password: String,
    #[serde(default = "default_remote_path")]
    pub remote_path: String,
    #[serde(default)]
    pub auto_sync: bool,
    #[serde(default)]
    pub allow_insecure_http: bool,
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
            allow_insecure_http: false,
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
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("last_sync_ms", &self.last_sync_ms)
            .field("last_sync_status", &self.last_sync_status)
            .field("last_etag", &self.last_etag)
            .finish()
    }
}

impl WebDavConfig {
    pub fn load_or_default(config_dir: &Path) -> Self {
        let Ok(text) = fs::read_to_string(config_dir.join(WEBDAV_CONFIG_FILE)) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    /// Loads `webdav.json`, migrating any legacy plaintext `"password"` into `secrets` and
    /// scrubbing `"password"` from disk before hydrating `self.password`.
    pub fn load_with_secrets(config_dir: &Path, secrets: &dyn WebDavSecretStore) -> Self {
        let path = config_dir.join(WEBDAV_CONFIG_FILE);
        let Ok(text) = fs::read_to_string(&path) else {
            return Self {
                password: secrets.get_password().ok().flatten().unwrap_or_default(),
                ..Self::default()
            };
        };
        let Ok(raw) = serde_json::from_str::<serde_json::Value>(&text) else {
            return Self::default();
        };
        let has_legacy_field = raw
            .as_object()
            .is_some_and(|obj| obj.contains_key("password"));
        let Ok(mut config) = serde_json::from_value::<Self>(raw) else {
            return Self::default();
        };
        let legacy_password = std::mem::take(&mut config.password);
        if !legacy_password.is_empty() {
            if secrets.set_password(&legacy_password).is_ok() {
                let _ = config.save(config_dir);
            }
            config.password = legacy_password;
        } else {
            if has_legacy_field {
                let _ = config.save(config_dir);
            }
            config.password = secrets.get_password().ok().flatten().unwrap_or_default();
        }
        config
    }

    pub fn save_with_secrets(
        &mut self,
        config_dir: &Path,
        secrets: &dyn WebDavSecretStore,
    ) -> anyhow::Result<()> {
        if !self.password.is_empty() {
            secrets
                .set_password(&self.password)
                .context("save WebDAV password to secret store")?;
        } else {
            self.password = secrets.get_password().ok().flatten().unwrap_or_default();
        }
        self.save(config_dir)
    }

    pub fn clear_with_secrets(
        config_dir: &Path,
        secrets: &dyn WebDavSecretStore,
    ) -> anyhow::Result<Self> {
        secrets
            .delete_password()
            .context("delete WebDAV password from secret store")?;
        let path = config_dir.join(WEBDAV_CONFIG_FILE);
        if path.exists() {
            fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
        }
        Ok(Self::default())
    }

    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        let bytes = encode_pretty(self).context("encode webdav.json")?;
        atomic_write(&config_dir.join(WEBDAV_CONFIG_FILE), &bytes, true).context("save webdav.json")
    }

    pub(super) fn endpoint(&self) -> anyhow::Result<Endpoint> {
        let server_url =
            normalize_server_url_with_policy(&self.server_url, self.allow_insecure_http)?;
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
            allow_insecure_http: self.allow_insecure_http,
        })
    }
}

pub fn is_syncable_config_file(name: &str) -> bool {
    is_safe_filename(name) && SYNCABLE_CONFIG_FILES.contains(&name)
}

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

pub fn normalize_server_url(server_url: &str) -> anyhow::Result<String> {
    normalize_server_url_with_policy(server_url, false)
}

pub fn normalize_server_url_with_policy(
    server_url: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<String> {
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
    let scheme = trimmed.split_once("://").map(|(s, _)| s).unwrap_or("");
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        bail!("WebDAV server URL must start with https:// (or http:// on private LAN)");
    }
    if url_has_dot_segment(trimmed) {
        bail!("WebDAV server URL must not contain '.' or '..' path segments");
    }
    let mut url = Url::parse(trimmed).context("WebDAV server URL is invalid")?;
    if url.scheme() != "http" && url.scheme() != "https" {
        bail!("WebDAV server URL must start with https:// (or http:// on private LAN)");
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
    check_http_scheme_policy(&url, allow_insecure_http)?;
    if !url.path().ends_with('/') {
        let mut path = url.path().to_string();
        path.push('/');
        url.set_path(&path);
    }
    Ok(url.to_string())
}

pub fn remote_file_url(server_url: &str, remote_path: &str) -> anyhow::Result<Url> {
    remote_file_url_with_policy(server_url, remote_path, false)
}

pub fn remote_file_url_with_policy(
    server_url: &str,
    remote_path: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<Url> {
    let mut url = normalized_base(server_url, allow_insecure_http)?;
    for segment in remote_segments(remote_path)? {
        append_segment(&mut url, &segment)?;
    }
    Ok(url)
}

pub(super) fn remote_directory_urls(
    server_url: &str,
    remote_path: &str,
    allow_insecure_http: bool,
) -> anyhow::Result<Vec<Url>> {
    let segments = remote_segments(remote_path)?;
    if segments.len() <= 1 {
        return Ok(Vec::new());
    }
    let mut url = normalized_base(server_url, allow_insecure_http)?;
    let mut directories = Vec::with_capacity(segments.len() - 1);
    for segment in &segments[..segments.len() - 1] {
        append_segment(&mut url, segment)?;
        directories.push(url.clone());
    }
    Ok(directories)
}

fn normalized_base(server_url: &str, allow_insecure_http: bool) -> anyhow::Result<Url> {
    let text = normalize_server_url_with_policy(server_url, allow_insecure_http)?;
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

pub(super) struct Endpoint {
    pub(super) server_url: String,
    pub(super) remote_path: String,
    pub(super) username: String,
    pub(super) password: String,
    pub(super) allow_insecure_http: bool,
}
