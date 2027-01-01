use std::path::Path;
use std::sync::Arc;

use draki_plugin_autostart::{AutostartBackend, AutostartPlugin};
use thiserror::Error;

use crate::autostart::SparkAutostart;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutostartView {
    pub enabled: bool,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct AutostartToggleError {
    pub actual_enabled: bool,
    pub message: String,
}

pub fn autostart_plugin() -> AutostartPlugin<Arc<dyn AutostartBackend>> {
    super::install().autostart.plugin()
}

pub fn load_autostart_view() -> AutostartView {
    load_autostart_view_with(&super::install().autostart)
}

pub(crate) fn load_autostart_view_with(autostart: &SparkAutostart) -> AutostartView {
    match autostart.query_status() {
        Ok(enabled) => AutostartView {
            enabled,
            error: String::new(),
        },
        Err(err) => AutostartView {
            enabled: false,
            error: err.message,
        },
    }
}

pub fn set_autostart_enabled(enabled: bool) -> Result<bool, AutostartToggleError> {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    let result = set_autostart_enabled_with(
        &super::install().autostart,
        &super::super::spark_config_dir(),
        enabled,
    )?;
    super::super::emit_host_config_changed();
    Ok(result)
}

pub(crate) fn set_autostart_enabled_with(
    autostart: &SparkAutostart,
    config_dir: &Path,
    enabled: bool,
) -> Result<bool, AutostartToggleError> {
    match autostart.set_enabled(enabled) {
        Ok(actual) => {
            if let Err(err) = super::mutate_preferences_in(config_dir, |prefs| {
                prefs.insert(
                    "launch_at_login".to_string(),
                    serde_json::Value::Bool(actual),
                );
            }) {
                let message = crate::autostart::sanitize_autostart_error_text(
                    &format!("{err:#}"),
                    Some(config_dir),
                );
                return Err(AutostartToggleError {
                    actual_enabled: actual,
                    message: format!("failed to persist preferences ({message})"),
                });
            }
            Ok(actual)
        }
        Err(err) => {
            let actual_enabled = autostart.query_status().unwrap_or(false);
            Err(AutostartToggleError {
                actual_enabled,
                message: err.message,
            })
        }
    }
}

#[cfg(test)]
pub(crate) struct ClearAutostartGuard {
    prefs_path: std::path::PathBuf,
    prior_prefs: Option<Vec<u8>>,
}

#[cfg(test)]
impl ClearAutostartGuard {
    pub(crate) fn new() -> Self {
        super::super::isolate_test_runtime_dirs();
        let prefs_path = super::super::spark_config_dir().join(super::super::PREFERENCES_FILE);
        let prior_prefs = std::fs::read(&prefs_path).ok();
        let _ = super::install().autostart.set_enabled(false);
        Self {
            prefs_path,
            prior_prefs,
        }
    }
}

#[cfg(test)]
impl Drop for ClearAutostartGuard {
    fn drop(&mut self) {
        let _ = super::install().autostart.set_enabled(false);
        match &self.prior_prefs {
            Some(bytes) => {
                let _ = std::fs::write(&self.prefs_path, bytes);
            }
            None => {
                let _ = std::fs::remove_file(&self.prefs_path);
            }
        }
    }
}
