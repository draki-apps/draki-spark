//! Atomic filesystem writer and desktop [`AutostartBackend`] implementation for Spark.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use draki_plugin_autostart::{
    AutostartBackend, AutostartConfig, AutostartError, MockIoAutostartBackend,
};
use draki_runtime::{ALL_TARGETS, DESKTOP_TARGETS, TargetPlatform};

#[cfg(target_os = "macos")]
use super::platforms::{build_macos_launch_agent_plist, validate_macos_autostart_path};
#[cfg(target_os = "linux")]
use super::platforms::{
    build_xdg_desktop_entry, parse_xdg_desktop_enabled, resolve_xdg_autostart_dir_with,
};
#[cfg(target_os = "windows")]
use super::platforms::{format_windows_run_command, normalize_windows_exe_path};

static TEMP_NONCE: AtomicU64 = AtomicU64::new(1);

/// Atomically writes `contents` to `target` via a sibling temporary file and `rename`.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", test)),
    allow(dead_code)
)]
pub(crate) fn atomic_write_file(target: &Path, contents: &str) -> std::io::Result<()> {
    let parent = target.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "autostart target path has no parent directory",
        )
    })?;
    fs::create_dir_all(parent)?;

    let pid = std::process::id();
    let seq = TEMP_NONCE.fetch_add(1, Ordering::Relaxed);
    let file_name = target
        .file_name()
        .and_then(OsStr::to_str)
        .unwrap_or("autostart");
    let tmp_path = parent.join(format!(".{file_name}.tmp-{pid}-{seq}"));

    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o644);
    }
    let mut file = opts.open(&tmp_path)?;
    let write_res = (|| -> std::io::Result<()> {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, target)
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

#[cfg(target_os = "linux")]
fn linux_desktop_path(config: &AutostartConfig) -> Result<PathBuf, String> {
    let dir = resolve_xdg_autostart_dir_with(
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        dirs::home_dir().as_deref(),
    )?;
    Ok(dir.join(format!("{}.desktop", config.app_name())))
}

#[cfg(target_os = "macos")]
fn macos_plist_path(config: &AutostartConfig) -> Result<PathBuf, String> {
    let home =
        dirs::home_dir().ok_or_else(|| "unable to locate user home directory".to_string())?;
    Ok(home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{}.plist", config.app_name())))
}

#[cfg(target_os = "linux")]
fn enable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    if !config.app_path().exists() {
        return Err(AutostartError::BackendFailed {
            operation: "enable",
            message: "executable path does not exist".to_string(),
        });
    }
    let path = linux_desktop_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "enable",
        message,
    })?;
    let entry = build_xdg_desktop_entry(
        config.app_name(),
        config.app_path(),
        &config.effective_args(),
    )
    .map_err(|message| AutostartError::BackendFailed {
        operation: "enable",
        message,
    })?;
    atomic_write_file(&path, &entry).map_err(|err| AutostartError::BackendFailed {
        operation: "enable",
        message: err.to_string(),
    })
}

#[cfg(target_os = "macos")]
fn enable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    validate_macos_autostart_path(config.app_path()).map_err(|message| {
        AutostartError::BackendFailed {
            operation: "enable",
            message,
        }
    })?;
    if !config.app_path().exists() {
        return Err(AutostartError::BackendFailed {
            operation: "enable",
            message: "executable path does not exist".to_string(),
        });
    }
    let plist_path = macos_plist_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "enable",
        message,
    })?;
    let xml = build_macos_launch_agent_plist(
        config.app_name(),
        super::SPARK_AUTOSTART_APP_ID,
        config.app_path(),
        &config.effective_args(),
    )
    .map_err(|message| AutostartError::BackendFailed {
        operation: "enable",
        message,
    })?;
    atomic_write_file(&plist_path, &xml).map_err(|err| AutostartError::BackendFailed {
        operation: "enable",
        message: err.to_string(),
    })
}

#[cfg(target_os = "windows")]
fn enable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    let raw_path = config.app_path().to_string_lossy();
    let normalized =
        normalize_windows_exe_path(&raw_path).map_err(|message| AutostartError::BackendFailed {
            operation: "enable",
            message,
        })?;
    let _ =
        format_windows_run_command(&normalized, &config.effective_args()).map_err(|message| {
            AutostartError::BackendFailed {
                operation: "enable",
                message,
            }
        })?;
    if !Path::new(&normalized).exists() {
        return Err(AutostartError::BackendFailed {
            operation: "enable",
            message: "executable path does not exist".to_string(),
        });
    }
    let win_cfg = AutostartConfig::new(config.app_name(), PathBuf::from(normalized))?
        .with_args(config.args().iter().cloned())?
        .with_hidden(config.hidden());
    draki_plugin_autostart::SystemAutostartBackend.enable(&win_cfg)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn enable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    draki_plugin_autostart::SystemAutostartBackend.enable(config)
}

#[cfg(target_os = "linux")]
fn disable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    let path = linux_desktop_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "disable",
        message,
    })?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AutostartError::BackendFailed {
            operation: "disable",
            message: err.to_string(),
        }),
    }
}

#[cfg(target_os = "macos")]
fn disable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    let path = macos_plist_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "disable",
        message,
    })?;
    match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(AutostartError::BackendFailed {
            operation: "disable",
            message: err.to_string(),
        }),
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn disable_os(config: &AutostartConfig) -> Result<(), AutostartError> {
    draki_plugin_autostart::SystemAutostartBackend.disable(config)
}

#[cfg(target_os = "linux")]
fn is_enabled_os(config: &AutostartConfig) -> Result<bool, AutostartError> {
    let path = linux_desktop_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "is_enabled",
        message,
    })?;
    match fs::read_to_string(&path) {
        Ok(contents) => Ok(parse_xdg_desktop_enabled(&contents)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(AutostartError::BackendFailed {
            operation: "is_enabled",
            message: err.to_string(),
        }),
    }
}

#[cfg(target_os = "macos")]
fn is_enabled_os(config: &AutostartConfig) -> Result<bool, AutostartError> {
    let path = macos_plist_path(config).map_err(|message| AutostartError::BackendFailed {
        operation: "is_enabled",
        message,
    })?;
    Ok(path.is_file())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn is_enabled_os(config: &AutostartConfig) -> Result<bool, AutostartError> {
    draki_plugin_autostart::SystemAutostartBackend.is_enabled(config)
}

/// Hardened cross-OS desktop [`AutostartBackend`] for Spark.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SparkDesktopAutostartBackend;

impl AutostartBackend for SparkDesktopAutostartBackend {
    fn enable(&self, config: &AutostartConfig) -> Result<(), AutostartError> {
        config.validate()?;
        if let Some(hub) = draki_runtime::mock_io::global_hub() {
            return MockIoAutostartBackend::new(hub).enable(config);
        }
        enable_os(config)
    }

    fn disable(&self, config: &AutostartConfig) -> Result<(), AutostartError> {
        config.validate()?;
        if let Some(hub) = draki_runtime::mock_io::global_hub() {
            return MockIoAutostartBackend::new(hub).disable(config);
        }
        disable_os(config)
    }

    fn is_enabled(&self, config: &AutostartConfig) -> Result<bool, AutostartError> {
        config.validate()?;
        if let Some(hub) = draki_runtime::mock_io::global_hub() {
            return MockIoAutostartBackend::new(hub).is_enabled(config);
        }
        is_enabled_os(config)
    }

    fn supported_targets(&self) -> &'static [TargetPlatform] {
        if draki_runtime::mock_io::global_hub().is_some() {
            ALL_TARGETS
        } else {
            DESKTOP_TARGETS
        }
    }
}
