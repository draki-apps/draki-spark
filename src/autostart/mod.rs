//! Host facade over [`draki_plugin_autostart`] for Spark launch-at-login.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use draki_plugin_autostart::{
    AutostartBackend, AutostartConfig, AutostartError, AutostartPlugin, AutostartStatus,
    EVENT_ERROR, EVENT_STATUS, InMemoryAutostartBackend, PLUGIN_NAME, SystemAutostartBackend,
};
use draki_runtime::AppHandle;
use thiserror::Error;

/// Bundle identifier registered as the OS LaunchAgent / XDG / Registry entry name.
pub const SPARK_AUTOSTART_APP_ID: &str = "dev.draki.spark";

/// Sanitized autostart operation error safe to display in Settings UI.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct AutostartSyncError {
    pub message: String,
}

impl AutostartSyncError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

struct UnavailableAutostartBackend {
    reason: String,
}

impl AutostartBackend for UnavailableAutostartBackend {
    fn enable(&self, _config: &AutostartConfig) -> Result<(), AutostartError> {
        Err(AutostartError::BackendFailed {
            operation: "enable",
            message: self.reason.clone(),
        })
    }

    fn disable(&self, _config: &AutostartConfig) -> Result<(), AutostartError> {
        Err(AutostartError::BackendFailed {
            operation: "disable",
            message: self.reason.clone(),
        })
    }

    fn is_enabled(&self, _config: &AutostartConfig) -> Result<bool, AutostartError> {
        Err(AutostartError::BackendFailed {
            operation: "is_enabled",
            message: self.reason.clone(),
        })
    }
}

/// Shared launch-at-login controller backing both [`AutostartPlugin`] and Settings actions.
pub struct SparkAutostart {
    config: AutostartConfig,
    backend: Arc<dyn AutostartBackend>,
    app_handle: Mutex<Option<AppHandle>>,
    #[cfg(test)]
    in_memory: bool,
}

impl SparkAutostart {
    pub fn new(config: AutostartConfig, backend: Arc<dyn AutostartBackend>) -> Self {
        Self {
            config,
            backend,
            app_handle: Mutex::new(None),
            #[cfg(test)]
            in_memory: false,
        }
    }

    pub fn from_resolved(
        resolved: Result<AutostartConfig, String>,
        backend: Arc<dyn AutostartBackend>,
    ) -> Self {
        match resolved {
            Ok(config) => Self::new(config, backend),
            Err(reason) => Self::new(
                fallback_autostart_config(),
                Arc::new(UnavailableAutostartBackend { reason }),
            ),
        }
    }

    /// Production OS autostart controller targeting the running Spark executable with `--hidden`.
    pub fn system() -> Self {
        Self::from_resolved(
            resolve_spark_autostart_config(),
            Arc::new(SystemAutostartBackend),
        )
    }

    /// Hermetic in-memory controller used in unit tests and headless test sessions (`SPARK_HEADLESS_TEST=1`).
    pub fn in_memory() -> Self {
        let config =
            resolve_spark_autostart_config().unwrap_or_else(|_| fallback_autostart_config());
        #[cfg(test)]
        {
            let mut controller = Self::new(config, Arc::new(InMemoryAutostartBackend::new()));
            controller.in_memory = true;
            controller
        }
        #[cfg(not(test))]
        {
            Self::new(config, Arc::new(InMemoryAutostartBackend::new()))
        }
    }

    #[cfg(test)]
    pub(crate) fn is_in_memory(&self) -> bool {
        self.in_memory
    }

    pub fn config(&self) -> &AutostartConfig {
        &self.config
    }

    pub fn plugin(&self) -> AutostartPlugin<Arc<dyn AutostartBackend>> {
        AutostartPlugin::with_backend(self.config().clone(), Arc::clone(&self.backend))
    }

    pub fn attach_app_handle(&self, handle: AppHandle) {
        let mut guard = self
            .app_handle
            .lock()
            .expect("spark autostart app_handle mutex poisoned");
        *guard = Some(handle);
    }

    pub fn query_status(&self) -> Result<bool, AutostartSyncError> {
        self.config.validate().map_err(|err| {
            AutostartSyncError::new(sanitize_autostart_error(&err, Some(self.config.app_path())))
        })?;
        self.backend.is_enabled(&self.config).map_err(|err| {
            AutostartSyncError::new(sanitize_autostart_error(&err, Some(self.config.app_path())))
        })
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<bool, AutostartSyncError> {
        self.config.validate().map_err(|err| {
            let message = sanitize_autostart_error(&err, Some(self.config.app_path()));
            self.emit_error(&message);
            AutostartSyncError::new(message)
        })?;
        let op = if enabled {
            self.backend.enable(&self.config)
        } else {
            self.backend.disable(&self.config)
        };
        if let Err(err) = op {
            let message = sanitize_autostart_error(&err, Some(self.config.app_path()));
            self.emit_error(&message);
            return Err(AutostartSyncError::new(message));
        }
        let actual = self.backend.is_enabled(&self.config).unwrap_or(enabled);
        self.emit_status(actual);
        Ok(actual)
    }

    fn current_handle(&self) -> Option<AppHandle> {
        let guard = self
            .app_handle
            .lock()
            .expect("spark autostart app_handle mutex poisoned");
        guard.clone()
    }

    fn emit_status(&self, enabled: bool) {
        let Some(handle) = self.current_handle() else {
            return;
        };
        let payload = AutostartStatus {
            app_name: self.config.app_name().to_string(),
            enabled,
        };
        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = handle.emit_plugin_event(PLUGIN_NAME, EVENT_STATUS, json);
        }
    }

    fn emit_error(&self, message: &str) {
        let Some(handle) = self.current_handle() else {
            return;
        };
        let _ = handle.emit_plugin_event(PLUGIN_NAME, EVENT_ERROR, message.to_string());
    }
}

/// Inspects process arguments for `--hidden` or `--minimized` while ignoring unknown
/// macOS LaunchServices flags (such as `-psn_*` or `-NSDocumentRevisionsDebugMode`).
pub fn should_start_hidden_from_os_args() -> bool {
    should_start_hidden_from_args(std::env::args_os())
}

pub fn should_start_hidden_from_args<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter().skip(1).any(|arg| {
        arg.as_ref() == OsStr::new("--hidden") || arg.as_ref() == OsStr::new("--minimized")
    })
}

fn resolve_spark_autostart_config() -> Result<AutostartConfig, String> {
    let appimage = cfg!(target_os = "linux")
        .then(|| std::env::var_os("APPIMAGE"))
        .flatten();
    let abs_exe = appimage::resolve_autostart_exe_with(
        cfg!(target_os = "linux"),
        appimage.as_deref(),
        std::env::current_exe().map_err(|_| "unable to resolve current executable path"),
        std::env::current_dir().map_err(|_| "unable to resolve absolute executable path"),
    )?;
    let config = AutostartConfig::new(SPARK_AUTOSTART_APP_ID, &abs_exe)
        .map_err(|err| sanitize_autostart_error(&err, Some(&abs_exe)))?;
    Ok(config.with_hidden(true))
}

fn fallback_autostart_config() -> AutostartConfig {
    #[cfg(windows)]
    let placeholder = PathBuf::from(r"C:\Program Files\Spark\spark.exe");
    #[cfg(not(windows))]
    let placeholder = PathBuf::from("/Applications/Spark.app/Contents/MacOS/spark");

    AutostartConfig::new(SPARK_AUTOSTART_APP_ID, placeholder)
        .expect("static fallback autostart config must be valid")
        .with_hidden(true)
}

/// Converts an [`AutostartError`] into a clear UI message with zero absolute-path leaks.
pub fn sanitize_autostart_error(err: &AutostartError, configured_path: Option<&Path>) -> String {
    match err {
        AutostartError::InvalidAppName { reason } => {
            format!(
                "invalid application identifier ({})",
                sanitize_autostart_error_text(reason, configured_path)
            )
        }
        AutostartError::InvalidExecutablePath { reason, .. } => {
            sanitize_autostart_error_text(reason, configured_path)
        }
        AutostartError::InvalidArg { reason } => {
            format!(
                "invalid launch argument ({})",
                sanitize_autostart_error_text(reason, configured_path)
            )
        }
        AutostartError::BackendFailed { operation, message } => {
            let cleaned = sanitize_autostart_error_text(message, configured_path);
            if cleaned.starts_with("application executable") {
                cleaned
            } else {
                format!("{operation} failed: {cleaned}")
            }
        }
    }
}

/// Redacts filesystem paths (including configured app path, home directory, and OS path tokens)
/// from raw backend or event error strings before surfacing them in the UI.
pub fn sanitize_autostart_error_text(raw: &str, configured_path: Option<&Path>) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "unknown autostart error".to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("app path doesn't exist") || lower.contains("executable path does not exist")
    {
        return "application executable was not found (run Spark from an installed app bundle)"
            .to_string();
    }
    if lower.contains("app path is not absolute")
        || lower.contains("executable path must be absolute")
    {
        return "application executable path must be absolute".to_string();
    }

    let mut sanitized = trimmed.to_string();
    if let Some(path) = configured_path {
        let lossy = path.to_string_lossy();
        if lossy.len() > 1 {
            sanitized = sanitized.replace(lossy.as_ref(), "<app>");
        }
    }
    if let Some(home) = dirs::home_dir() {
        let home_str = home.to_string_lossy();
        if home_str.len() > 1 {
            sanitized = sanitized.replace(home_str.as_ref(), "<path>");
        }
    }
    redact_quoted_and_token_paths(&sanitized)
}

fn redact_quoted_and_token_paths(input: &str) -> String {
    let unquoted = redact_delimited_paths(&redact_delimited_paths(input, '`'), '"');
    unquoted
        .split_whitespace()
        .map(redact_path_token)
        .collect::<Vec<_>>()
        .join(" ")
}

fn redact_delimited_paths(input: &str, quote: char) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(quote) {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + quote.len_utf8()..];
        let Some(end) = after_open.find(quote) else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &after_open[..end];
        out.push(quote);
        if looks_like_absolute_path(inner) {
            out.push_str("<path>");
        } else {
            out.push_str(inner);
        }
        out.push(quote);
        rest = &after_open[end + quote.len_utf8()..];
    }
    out.push_str(rest);
    out
}

fn redact_path_token(token: &str) -> String {
    let trimmed = token.trim_matches(|ch: char| {
        matches!(ch, '\'' | '"' | '`' | '(' | ')' | '[' | ']' | ',' | ';')
    });
    if looks_like_absolute_path(trimmed) {
        return token.replacen(trimmed, "<path>", 1);
    }
    if let Some(after_scheme) = trimmed.strip_prefix("file://")
        && looks_like_absolute_path(after_scheme)
    {
        return token.replacen(after_scheme, "<path>", 1);
    }
    if let Some((_, rhs)) = trimmed.split_once('=')
        && looks_like_absolute_path(rhs)
    {
        return token.replacen(rhs, "<path>", 1);
    }
    token.to_string()
}

fn looks_like_absolute_path(candidate: &str) -> bool {
    if let Some(rest) = candidate.strip_prefix('/') {
        return rest
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_'));
    }
    let bytes = candidate.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

mod appimage;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_appimage;
