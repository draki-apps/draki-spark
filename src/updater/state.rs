use std::sync::{Arc, Mutex};

use draki_plugin_updater::{
    AvailableUpdate, InstallSummary, UpdateCheckResult, UpdateListener, UpdateProgress,
    UpdaterEngine, UpdaterError,
};
use draki_runtime::AppHandle;
use serde::{Deserialize, Serialize};
use url::Url;

use super::baseline::BaselineCache;
use super::engine::lock_mutex;
use super::package::progress_percent;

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

impl SparkUpdateState {
    pub(in crate::updater) fn with_current_version(current_version: impl Into<String>) -> Self {
        Self {
            status: "idle".to_owned(),
            current_version: current_version.into(),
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

impl Default for SparkUpdateState {
    fn default() -> Self {
        Self::with_current_version(env!("CARGO_PKG_VERSION"))
    }
}

pub(in crate::updater) struct UpdateHub {
    pub(in crate::updater) state: Mutex<SparkUpdateState>,
    pub(in crate::updater) pending: Mutex<Option<AvailableUpdate>>,
    pub(in crate::updater) app_handle: Mutex<Option<AppHandle>>,
    pub(in crate::updater) baseline_override: Mutex<Option<Vec<u8>>>,
    pub(in crate::updater) baseline_cache: Option<BaselineCache>,
    pub(in crate::updater) current_version: String,
    pub(in crate::updater) platform_key: String,
}

impl UpdateHub {
    pub(in crate::updater) fn new(
        app_handle: Option<AppHandle>,
        current_version: String,
        platform_key: String,
        baseline_cache: Option<BaselineCache>,
    ) -> Self {
        Self {
            state: Mutex::new(SparkUpdateState::with_current_version(
                current_version.clone(),
            )),
            pending: Mutex::new(None),
            app_handle: Mutex::new(app_handle),
            baseline_override: Mutex::new(None),
            baseline_cache,
            current_version,
            platform_key,
        }
    }

    pub(in crate::updater) fn snapshot(&self) -> SparkUpdateState {
        lock_mutex(&self.state).clone()
    }

    pub(in crate::updater) fn publish(&self, mutate: impl FnOnce(&mut SparkUpdateState)) {
        let snapshot = {
            let mut state = lock_mutex(&self.state);
            mutate(&mut state);
            state.clone()
        };
        self.emit(&snapshot);
    }

    pub(in crate::updater) fn emit(&self, state: &SparkUpdateState) {
        let attached = lock_mutex(&self.app_handle).clone();
        let Some(handle) = attached.or_else(crate::runtime_bridge::current_app_handle) else {
            return;
        };
        let Ok(payload) = serde_json::to_string(state) else {
            return;
        };
        let _ = handle.emit_plugin_event("spark-updater", "state-changed", payload);
    }

    pub(in crate::updater) fn mark_up_to_date(&self) {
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

    pub(in crate::updater) fn note_install_summary(
        &self,
        summary: &InstallSummary,
        had_blockmap: bool,
        had_baseline: bool,
    ) {
        let differential = summary.used_differential;
        let downloaded = summary.downloaded_bytes;
        let total = summary.total_bytes;
        let message = format_install_message(summary, had_blockmap, had_baseline);
        self.publish(|state| {
            state.status = "installed".to_owned();
            state.used_differential = differential;
            state.downloaded_bytes = downloaded;
            state.total_bytes = total;
            state.progress_percent = 100;
            state.message = message;
        });
    }

    /// Returns the cached verified package baseline matching the active Spark
    /// version and platform, falling back to `None` (full download) when no
    /// valid baseline archive is cached. Never reads `std::env::current_exe()`.
    pub(in crate::updater) fn baseline_bytes(&self) -> Option<Vec<u8>> {
        if let Some(bytes) = lock_mutex(&self.baseline_override).clone() {
            return Some(bytes);
        }
        self.baseline_cache
            .as_ref()?
            .load_matching(&self.current_version, &self.platform_key)
    }
}

pub(in crate::updater) fn format_byte_count(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

pub(in crate::updater) fn format_install_message(
    summary: &InstallSummary,
    had_blockmap: bool,
    had_baseline: bool,
) -> String {
    let downloaded = summary.downloaded_bytes;
    let total = summary.total_bytes;
    if summary.used_differential {
        if total > 0 {
            let saved = total.saturating_sub(downloaded);
            let saved_pct = (saved as f64 * 100.0) / (total as f64);
            return format!(
                "Installed differential update (downloaded {} of {}, saved {} / {saved_pct:.1}%)",
                format_byte_count(downloaded),
                format_byte_count(total),
                format_byte_count(saved),
            );
        }
        return "Installed differential update".to_owned();
    }
    if had_blockmap {
        let size = format_byte_count(total.max(downloaded));
        if had_baseline {
            return format!("Installed update via full download fallback ({size})");
        }
        return format!("Installed full update ({size}; no cached baseline for delta)");
    }
    if total > 0 {
        return format!("Installed full update ({})", format_byte_count(total));
    }
    "Installed update".to_owned()
}

pub(in crate::updater) struct HubListener {
    pub(in crate::updater) hub: Arc<UpdateHub>,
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
            state.message = if progress.total_bytes > 0 {
                format!(
                    "Downloading update ({} / {})",
                    format_byte_count(progress.downloaded_bytes),
                    format_byte_count(progress.total_bytes),
                )
            } else {
                "Downloading update".to_owned()
            };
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

pub(in crate::updater) enum PendingUpdate {
    Ready(Box<AvailableUpdate>),
    Finished,
}

pub(in crate::updater) fn pending_or_check(
    engine: &UpdaterEngine,
    hub: &UpdateHub,
) -> PendingUpdate {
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
