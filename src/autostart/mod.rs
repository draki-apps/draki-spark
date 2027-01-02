//! Host facade over [`draki_plugin_autostart`] for Spark launch-at-login.

mod appimage;
mod backend;
mod platforms;
mod redact;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_appimage;
#[cfg(test)]
mod tests_platforms;

use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use draki_plugin_autostart::{
    AutostartBackend, AutostartConfig, AutostartError, AutostartPlugin, AutostartStatus,
    EVENT_ERROR, EVENT_STATUS, InMemoryAutostartBackend, PLUGIN_NAME,
};
use draki_runtime::AppHandle;
use thiserror::Error;

pub use redact::{sanitize_autostart_error, sanitize_autostart_error_text};

/// Bundle identifier registered as the OS LaunchAgent / XDG / Registry entry name.
pub const SPARK_AUTOSTART_APP_ID: &str = "dev.draki.spark";

fn lock_poison_safe<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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
            Arc::new(backend::SparkDesktopAutostartBackend),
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
        *lock_poison_safe(&self.app_handle) = Some(handle);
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
        lock_poison_safe(&self.app_handle).clone()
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
    #[cfg(windows)]
    let abs_exe = {
        let raw = abs_exe.to_string_lossy();
        PathBuf::from(platforms::normalize_windows_exe_path(&raw)?)
    };
    let config = AutostartConfig::new(SPARK_AUTOSTART_APP_ID, &abs_exe)
        .map_err(|err| sanitize_autostart_error(&err, Some(&abs_exe)))?;
    Ok(config.with_hidden(true))
}

fn fallback_autostart_config() -> AutostartConfig {
    #[cfg(windows)]
    let placeholder = PathBuf::from(r"C:\Program Files\Spark\spark.exe");
    #[cfg(not(windows))]
    let placeholder = PathBuf::from("/Applications/Spark.app/Contents/MacOS/spark");

    let Ok(config) = AutostartConfig::new(SPARK_AUTOSTART_APP_ID, placeholder) else {
        unreachable!("static fallback autostart config is valid");
    };
    config.with_hidden(true)
}
