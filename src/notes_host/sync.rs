use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use spark_core::notes::{NotesStore, unix_now_ms};
use spark_core::webdav_sync::{
    AutoSyncCoordinator, WEBDAV_SECRET_ACCOUNT, WEBDAV_SECRET_SERVICE, WebDavConfig,
    WebDavSecretStore, WebDavSyncState, pull_and_record_with_secrets, push_and_record_with_secrets,
};
use tokio_util::sync::CancellationToken;

use super::super::settings_host::{active_secret_backend, resolve_service};
use super::active_notes_config_dir;

pub type NotesSyncFuture = super::super::BoxedFuture<NotesSyncFeedback>;

/// Live WebDAV synchronization telemetry rendered in the `/notes` bottom status bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesSyncSnapshot {
    /// `"local"` | `"synced"` | `"pending"` | `"syncing"` | `"conflict"` | `"error"`
    pub status: String,
    pub configured: bool,
    pub auto_sync: bool,
    pub sync_notes_enabled: bool,
    pub conflict_count: usize,
    pub last_sync_ms: Option<i64>,
    pub detail: String,
}

impl Default for NotesSyncSnapshot {
    fn default() -> Self {
        Self {
            status: "local".to_string(),
            configured: false,
            auto_sync: false,
            sync_notes_enabled: true,
            conflict_count: 0,
            last_sync_ms: None,
            detail: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesSyncFeedback {
    pub ok: bool,
    pub message: String,
    pub snapshot: NotesSyncSnapshot,
}

#[derive(Default)]
pub(crate) struct NotesSyncRuntime {
    pub(crate) coordinator: AutoSyncCoordinator,
    pub(crate) save_cancel: Option<CancellationToken>,
    pub(crate) auto_sync_cancel: Option<CancellationToken>,
    pub(crate) in_flight: bool,
    pub(crate) last_error: Option<String>,
}

struct DiskSyncInputs {
    config: WebDavConfig,
    conflict_count: usize,
    last_sync_ms: Option<i64>,
}

impl DiskSyncInputs {
    fn load(dir: &Path, secrets: &dyn WebDavSecretStore) -> Self {
        let config = WebDavConfig::load_with_secrets(dir, secrets);
        let (_, fs_conflicts) = NotesStore::new(dir).note_counts();
        let state = WebDavSyncState::load_or_default(dir);
        Self {
            conflict_count: fs_conflicts.max(state.last_conflict_count),
            last_sync_ms: state.last_sync_ms.or(config.last_sync_ms),
            config,
        }
    }
}

fn sync_runtime() -> &'static Mutex<NotesSyncRuntime> {
    static STATE: OnceLock<Mutex<NotesSyncRuntime>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(NotesSyncRuntime::default()))
}

pub(super) fn supersede_save_token(parent: &CancellationToken) -> CancellationToken {
    let mut tracker = super::super::lock_mutex(sync_runtime());
    let child = parent.child_token();
    if let Some(prev) = tracker.save_cancel.replace(child.clone()) {
        prev.cancel();
    }
    child
}

pub(super) fn cancel_save_token() {
    let mut tracker = super::super::lock_mutex(sync_runtime());
    if let Some(prev) = tracker.save_cancel.take() {
        prev.cancel();
    }
}

struct NotesHostSecrets {
    service: String,
}

impl NotesHostSecrets {
    fn active() -> Self {
        Self {
            service: resolve_service(WEBDAV_SECRET_SERVICE),
        }
    }
}

impl WebDavSecretStore for NotesHostSecrets {
    fn get_password(&self) -> anyhow::Result<Option<String>> {
        active_secret_backend().get_secret(&self.service, WEBDAV_SECRET_ACCOUNT)
    }
    fn set_password(&self, password: &str) -> anyhow::Result<()> {
        active_secret_backend().set_secret(&self.service, WEBDAV_SECRET_ACCOUNT, password)
    }
    fn delete_password(&self) -> anyhow::Result<()> {
        active_secret_backend().delete_secret(&self.service, WEBDAV_SECRET_ACCOUNT)
    }
}

pub fn current_notes_sync_snapshot() -> NotesSyncSnapshot {
    let dir = active_notes_config_dir();
    let mut tracker = super::super::lock_mutex(sync_runtime());
    compute_sync_snapshot_in(&dir, &NotesHostSecrets::active(), &mut tracker)
}

pub(crate) fn compute_sync_snapshot_in(
    dir: &Path,
    secrets: &dyn WebDavSecretStore,
    tracker: &mut NotesSyncRuntime,
) -> NotesSyncSnapshot {
    snapshot_from_inputs(DiskSyncInputs::load(dir, secrets), tracker)
}

fn snapshot_from_inputs(
    inputs: DiskSyncInputs,
    tracker: &mut NotesSyncRuntime,
) -> NotesSyncSnapshot {
    let cfg = inputs.config;
    tracker.coordinator.update_config(cfg.clone());
    let configured = cfg.enabled && !cfg.server_url.trim().is_empty();
    let persisted_err = cfg
        .last_sync_status
        .as_deref()
        .filter(|msg| msg.starts_with("error:"))
        .map(ToOwned::to_owned);
    let active_error = tracker.last_error.clone().or(persisted_err);
    let status = resolve_sync_status(
        tracker.in_flight,
        configured && cfg.sync_notes,
        inputs.conflict_count,
        active_error.is_some(),
        tracker.coordinator.is_dirty() && cfg.auto_sync,
        inputs.last_sync_ms.is_some(),
    );
    let detail = redact_secret(
        active_error
            .as_deref()
            .or(cfg.last_sync_status.as_deref())
            .unwrap_or_default(),
        &cfg.password,
    );
    NotesSyncSnapshot {
        status: status.to_string(),
        configured,
        auto_sync: cfg.auto_sync,
        sync_notes_enabled: cfg.sync_notes,
        conflict_count: inputs.conflict_count,
        last_sync_ms: inputs.last_sync_ms,
        detail,
    }
}

fn resolve_sync_status(
    in_flight: bool,
    remote_sync_active: bool,
    conflict_count: usize,
    has_error: bool,
    dirty_auto_sync: bool,
    has_synced_before: bool,
) -> &'static str {
    if in_flight {
        "syncing"
    } else if conflict_count > 0 {
        "conflict"
    } else if !remote_sync_active {
        "local"
    } else if has_error {
        "error"
    } else if dirty_auto_sync || !has_synced_before {
        "pending"
    } else {
        "synced"
    }
}

/// Marks local Quick Notes dirty and arms the 15-second debounced WebDAV auto-sync timer.
pub fn notify_notes_mutated() -> NotesSyncSnapshot {
    notify_notes_mutated_in(&active_notes_config_dir())
}

pub(super) fn notify_notes_mutated_in(dir: &Path) -> NotesSyncSnapshot {
    let inputs = DiskSyncInputs::load(dir, &NotesHostSecrets::active());
    let runtime = super::super::install();
    let mut spawn_delay: Option<(Duration, CancellationToken)> = None;
    let snapshot = {
        let mut tracker = super::super::lock_mutex(sync_runtime());
        tracker.coordinator.update_config(inputs.config.clone());
        if tracker.coordinator.is_active() && inputs.config.sync_notes {
            tracker.coordinator.mark_dirty_at(unix_now_ms());
            tracker.last_error = None;
            let token = runtime.scope.token().child_token();
            if let Some(prev) = tracker.auto_sync_cancel.replace(token.clone()) {
                prev.cancel();
            }
            let wait_ms =
                u64::try_from(tracker.coordinator.debounce_ms().max(250)).unwrap_or(15_000);
            spawn_delay = Some((Duration::from_millis(wait_ms), token));
        }
        snapshot_from_inputs(inputs, &mut tracker)
    };
    if let Some((delay, cancel)) = spawn_delay {
        let dir_owned = dir.to_path_buf();
        runtime.tokio.spawn(async move {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {}
                () = wait_and_auto_push(dir_owned, delay) => {}
            }
        });
    }
    super::super::emit_host_config_changed();
    snapshot
}

async fn wait_and_auto_push(dir: PathBuf, delay: Duration) {
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let config = WebDavConfig::load_with_secrets(&dir, &NotesHostSecrets::active());
    let should_run = {
        let mut tracker = super::super::lock_mutex(sync_runtime());
        tracker.coordinator.update_config(config.clone());
        let ready = !tracker.in_flight
            && config.sync_notes
            && tracker.coordinator.should_push(unix_now_ms());
        if ready {
            tracker.in_flight = true;
        }
        ready
    };
    if !should_run {
        return;
    }
    emit_notes_sync_changed();
    let secret = config.password;
    let result = tokio::task::spawn_blocking(move || {
        push_and_record_with_secrets(&dir, &NotesHostSecrets::active())
    })
    .await;
    {
        let mut tracker = super::super::lock_mutex(sync_runtime());
        tracker.in_flight = false;
        let now_ms = unix_now_ms();
        match result {
            Ok(Ok(_)) => {
                tracker.coordinator.record_push_succeeded(now_ms);
                tracker.last_error = None;
            }
            Ok(Err(err)) => {
                tracker.coordinator.record_sync_failed(now_ms);
                tracker.last_error = Some(redact_secret(&format!("{err:#}"), &secret));
            }
            Err(err) => {
                tracker.coordinator.record_sync_failed(now_ms);
                tracker.last_error = Some(format!("WebDAV background task failed: {err}"));
            }
        }
    }
    emit_notes_sync_changed();
    super::super::emit_host_config_changed();
}

/// Immediate bidirectional WebDAV sync (`Pull` remote updates if present, then `Push` merged notes).
pub fn sync_notes_now_async() -> NotesSyncFuture {
    let runtime = super::super::install();
    let dir = active_notes_config_dir();
    {
        let mut tracker = super::super::lock_mutex(sync_runtime());
        if let Some(prev) = tracker.save_cancel.take() {
            prev.cancel();
        }
        if let Some(prev) = tracker.auto_sync_cancel.take() {
            prev.cancel();
        }
        tracker.in_flight = true;
        tracker.last_error = None;
    }
    emit_notes_sync_changed();
    Box::pin(async move {
        let sync_dir = dir.clone();
        let (ok, message) = runtime
            .tokio
            .spawn_blocking(move || execute_bidirectional_notes_sync(&sync_dir))
            .await
            .unwrap_or_else(|err| (false, format!("WebDAV sync task stopped: {err}")));
        let inputs = DiskSyncInputs::load(&dir, &NotesHostSecrets::active());
        let snapshot = {
            let mut tracker = super::super::lock_mutex(sync_runtime());
            tracker.in_flight = false;
            let now_ms = unix_now_ms();
            if ok {
                tracker.coordinator.record_pull_succeeded(now_ms);
                tracker.coordinator.record_push_succeeded(now_ms);
                tracker.last_error = None;
            } else {
                tracker.coordinator.record_sync_failed(now_ms);
                tracker.last_error = Some(message.clone());
            }
            snapshot_from_inputs(inputs, &mut tracker)
        };
        emit_notes_sync_changed();
        super::super::emit_host_config_changed();
        NotesSyncFeedback {
            ok,
            message,
            snapshot,
        }
    })
}

fn execute_bidirectional_notes_sync(dir: &Path) -> (bool, String) {
    let secrets = NotesHostSecrets::active();
    let config = WebDavConfig::load_with_secrets(dir, &secrets);
    if !config.enabled || config.server_url.trim().is_empty() {
        return (false, "WebDAV sync is not configured".to_string());
    }
    if let Err(err) = pull_and_record_with_secrets(dir, &secrets) {
        let msg = format!("{err:#}");
        if !msg.contains("404") && !msg.to_ascii_lowercase().contains("not found") {
            return (false, redact_secret(&msg, &config.password));
        }
    }
    match push_and_record_with_secrets(dir, &secrets) {
        Ok(outcome) => (true, redact_secret(&outcome.message, &config.password)),
        Err(err) => (false, redact_secret(&format!("{err:#}"), &config.password)),
    }
}

fn emit_notes_sync_changed() {
    if let Some(handle) = super::super::current_app_handle() {
        let _ = handle.emit_plugin_event("spark-notes", "sync-changed", "");
    }
}

fn redact_secret(message: &str, secret: &str) -> String {
    if secret.chars().count() < 3 {
        return message.to_string();
    }
    message.replace(secret, "[REDACTED]")
}

#[cfg(test)]
pub(crate) fn reset_notes_sync_runtime_for_test() {
    let mut tracker = super::super::lock_mutex(sync_runtime());
    if let Some(cancel) = tracker.save_cancel.take() {
        cancel.cancel();
    }
    if let Some(cancel) = tracker.auto_sync_cancel.take() {
        cancel.cancel();
    }
    *tracker = NotesSyncRuntime::default();
}
