use std::fmt;
use std::fs;
use std::future::Future;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};

use super::config::{WEBDAV_CONFIG_FILE, WebDavConfig, WebDavSecretStore};
use super::dav::{
    ConnectionReport, PutOutcome, SyncOutcome, download_snapshot, ensure_remote_dirs_async,
    format_sync_message, probe_connection, push_snapshot,
};
use super::fsutil::unix_now_ms;
use super::http::build_http_client;
use super::snapshot::{apply_snapshot_for, collect_local_snapshot_for};
use super::state::WebDavSyncState;

type Job = Box<dyn FnOnce(&reqwest::Client, &tokio::runtime::Runtime) + Send>;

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
    pub fn test_connection(&self) -> anyhow::Result<ConnectionReport> {
        let endpoint = self.config.endpoint()?;
        self.execute(move |http| async move { probe_connection(http, endpoint).await })
    }

    /// `MKCOL` for every parent of `remote_path`.
    pub fn ensure_remote_dirs(&self) -> anyhow::Result<()> {
        let endpoint = self.config.endpoint()?;
        self.execute(move |http| async move { ensure_remote_dirs_async(&http, &endpoint).await })
    }

    /// Uploads the local allowlisted snapshot (and Quick Notes when `sync_notes` is enabled).
    ///
    /// Sends `If-Match` when a remote `ETag` is known in `webdav_state.json` (or `webdav.json`),
    /// and recovers from HTTP `412 Precondition Failed` by pulling, three-way merging, and
    /// retrying `PUT` once instead of clobbering concurrent remote edits.
    pub fn push_config(&self, config_dir: &Path) -> anyhow::Result<SyncOutcome> {
        let mut sync_state = WebDavSyncState::load_or_default(config_dir);
        let if_match = sync_state
            .last_etag
            .clone()
            .or_else(|| self.config.last_etag.clone());
        let snapshot = collect_local_snapshot_for(config_dir, self.config.sync_notes)?;
        let endpoint = self.config.endpoint()?;
        let snapshot_for_put = snapshot.clone();
        match self.execute(move |http| async move {
            push_snapshot(http, endpoint, snapshot_for_put, if_match).await
        })? {
            PutOutcome::Saved(outcome) => {
                sync_state.last_etag = outcome.etag.clone();
                sync_state.last_sync_ms = Some(outcome.updated_at_ms);
                sync_state.last_conflict_count = 0;
                if self.config.sync_notes {
                    sync_state.record_bundle_notes(snapshot.notes.as_ref());
                }
                sync_state.save(config_dir)?;
                Ok(outcome)
            }
            PutOutcome::PreconditionFailed => {
                self.recover_from_precondition_failed(config_dir, &mut sync_state)
            }
        }
    }

    /// Downloads the remote snapshot and merges/restores it locally.
    pub fn pull_config(&self, config_dir: &Path) -> anyhow::Result<SyncOutcome> {
        let endpoint = self.config.endpoint()?;
        let (snapshot, etag) =
            self.execute(move |http| async move { download_snapshot(&http, &endpoint).await })?;
        let mut sync_state = WebDavSyncState::load_or_default(config_dir);
        let updated_at_ms = snapshot.updated_at_ms;
        let (files, notes_report, next_base) = apply_snapshot_for(
            config_dir,
            &snapshot,
            self.config.sync_notes,
            &sync_state.synced_notes,
        )?;
        sync_state.last_etag = etag.clone();
        sync_state.last_sync_ms = Some(unix_now_ms()?);
        sync_state.last_conflict_count = notes_report.conflict_count;
        if self.config.sync_notes {
            sync_state.synced_notes = next_base;
        }
        sync_state.save(config_dir)?;

        let file_count = files.len();
        Ok(SyncOutcome {
            file_count,
            files,
            note_count: notes_report.note_count,
            conflict_count: notes_report.conflict_count,
            conflict_files: notes_report.conflict_files,
            updated_at_ms,
            etag,
            message: format_sync_message(
                "Pulled",
                "from WebDAV",
                file_count,
                notes_report.note_count,
                notes_report.conflict_count,
            ),
        })
    }

    fn recover_from_precondition_failed(
        &self,
        config_dir: &Path,
        sync_state: &mut WebDavSyncState,
    ) -> anyhow::Result<SyncOutcome> {
        let pull_endpoint = self.config.endpoint()?;
        let (remote_snapshot, remote_etag) = self
            .execute(move |http| async move { download_snapshot(&http, &pull_endpoint).await })?;
        let (_, merge_report, next_base) = apply_snapshot_for(
            config_dir,
            &remote_snapshot,
            self.config.sync_notes,
            &sync_state.synced_notes,
        )?;
        sync_state.last_etag = remote_etag.clone();
        sync_state.last_sync_ms = Some(unix_now_ms()?);
        sync_state.last_conflict_count = merge_report.conflict_count;
        if self.config.sync_notes {
            sync_state.synced_notes = next_base;
        }
        sync_state.save(config_dir)?;

        let merged_snapshot = collect_local_snapshot_for(config_dir, self.config.sync_notes)?;
        let push_endpoint = self.config.endpoint()?;
        let merged_for_put = merged_snapshot.clone();
        match self.execute(move |http| async move {
            push_snapshot(http, push_endpoint, merged_for_put, remote_etag).await
        })? {
            PutOutcome::Saved(mut outcome) => {
                outcome.conflict_count = merge_report.conflict_count;
                outcome.conflict_files = merge_report.conflict_files;
                outcome.message = format_sync_message(
                    "Merged and pushed",
                    "to WebDAV",
                    outcome.file_count,
                    outcome.note_count,
                    outcome.conflict_count,
                );
                sync_state.last_etag = outcome.etag.clone();
                sync_state.last_sync_ms = Some(outcome.updated_at_ms);
                if self.config.sync_notes {
                    sync_state.record_bundle_notes(merged_snapshot.notes.as_ref());
                }
                sync_state.save(config_dir)?;
                Ok(outcome)
            }
            PutOutcome::PreconditionFailed => bail!(
                "Remote WebDAV bundle changed concurrently during conflict recovery (HTTP 412); remote changes were safely merged locally — retry push"
            ),
        }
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
pub fn push_and_record(config_dir: &Path) -> anyhow::Result<SyncOutcome> {
    let config = WebDavConfig::load_or_default(config_dir);
    run_with_config_and_record(config_dir, config, |client, dir| client.push_config(dir))
}

/// Pushes the local snapshot using credentials resolved through `secrets` and records status.
pub fn push_and_record_with_secrets(
    config_dir: &Path,
    secrets: &dyn WebDavSecretStore,
) -> anyhow::Result<SyncOutcome> {
    let config = WebDavConfig::load_with_secrets(config_dir, secrets);
    run_with_config_and_record(config_dir, config, |client, dir| client.push_config(dir))
}

/// Pulls the remote snapshot and records the outcome in `webdav.json`.
pub fn pull_and_record(config_dir: &Path) -> anyhow::Result<SyncOutcome> {
    let config = WebDavConfig::load_or_default(config_dir);
    run_with_config_and_record(config_dir, config, |client, dir| client.pull_config(dir))
}

/// Pulls the remote snapshot using credentials resolved through `secrets` and records status.
pub fn pull_and_record_with_secrets(
    config_dir: &Path,
    secrets: &dyn WebDavSecretStore,
) -> anyhow::Result<SyncOutcome> {
    let config = WebDavConfig::load_with_secrets(config_dir, secrets);
    run_with_config_and_record(config_dir, config, |client, dir| client.pull_config(dir))
}

fn run_with_config_and_record(
    config_dir: &Path,
    config: WebDavConfig,
    operation: impl FnOnce(&WebDavClient, &Path) -> anyhow::Result<SyncOutcome>,
) -> anyhow::Result<SyncOutcome> {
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
