#![allow(unused_imports)]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, ByteRange, InstallSummary, UpdateCheckResult, UpdateInstaller, UpdateListener,
    UpdateProgress, UpdateTransport, UpdaterConfig, UpdaterEngine, UpdaterError, UpdaterPlugin,
};
use draki_runtime::AppHandle;
use serde::{Deserialize, Serialize};
use url::Url;

use super::engine::*;
use super::http::*;
use super::package::*;
use super::state::*;

/// GitHub latest-download root for Spark release manifests and packages.
pub const DEFAULT_RELEASE_BASE_URL: &str =
    "https://github.com/draki-apps/spark/releases/latest/download";
pub(in crate::updater) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
pub(in crate::updater) const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// Maps an operating system and CPU architecture to a Spark manifest platform id.
///
/// Unknown targets return `"unknown"` so callers never invent a download triple.
pub fn manifest_platform_for(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("macos", "aarch64") => "macos-aarch64",
        ("macos", "x86_64") => "macos-x86_64",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        _ => "unknown",
    }
}
/// Manifest platform id for the binary currently being compiled.
pub fn current_manifest_platform() -> &'static str {
    manifest_platform_for(std::env::consts::OS, std::env::consts::ARCH)
}
/// Default HTTPS manifest URL for this host's platform triple.
pub fn default_manifest_url() -> String {
    let platform = current_manifest_platform();
    format!("{DEFAULT_RELEASE_BASE_URL}/update-manifest-{platform}.json")
}
/// HTTPS client that satisfies [`UpdateTransport`], including differential byte ranges.
///
/// The workspace `reqwest` client is async-only, so requests run on a private
/// current-thread Tokio runtime. That keeps the synchronous updater trait
/// callable from Spark's multi-thread runtime without nesting `block_on`.
pub struct ReqwestUpdateTransport {
    tx: Option<Sender<HttpJob>>,
    thread: Option<JoinHandle<()>>,
    https_only: bool,
}
impl ReqwestUpdateTransport {
    /// Builds an HTTPS-only transport whose `User-Agent` is `draki-spark/{version}`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn new(version: &str) -> Result<Self, UpdaterError> {
        Self::with_https_only(version, true)
    }

    /// `https_only` rejects `http://` and limits every hop to GitHub release hosts.
    ///
    /// Tests pass `false` so a loopback mock server can serve manifests.
    pub fn with_https_only(version: &str, https_only: bool) -> Result<Self, UpdaterError> {
        let restrict_hosts = https_only;
        let client = reqwest::Client::builder()
            .user_agent(format!("draki-spark/{version}"))
            .timeout(REQUEST_TIMEOUT)
            .connect_timeout(REQUEST_TIMEOUT)
            .https_only(https_only)
            .http1_only()
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() > 10 {
                    return attempt
                        .error(RejectedReleaseUrl("too many update redirects".to_owned()));
                }
                if restrict_hosts && let Err(message) = release_url_allowed(attempt.url(), false) {
                    return attempt.error(RejectedReleaseUrl(message));
                }
                attempt.follow()
            }))
            .build()
            .map_err(|err| {
                UpdaterError::Transport(format!("failed to build HTTP client: {err}"))
            })?;
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("spark-updater-http".to_owned())
            .spawn(move || http_worker(client, rx, ready_tx))
            .map_err(|err| {
                UpdaterError::Transport(format!("failed to start updater HTTP thread: {err}"))
            })?;
        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx: Some(tx),
                thread: Some(thread),
                https_only,
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(UpdaterError::Transport(err))
            }
            Err(_) => {
                let _ = thread.join();
                Err(UpdaterError::Transport(
                    "updater HTTP thread exited before it was ready".to_owned(),
                ))
            }
        }
    }

    pub(in crate::updater) fn ensure_url(&self, url: &Url) -> Result<(), UpdaterError> {
        release_url_allowed(url, !self.https_only).map_err(UpdaterError::Transport)
    }

    pub(in crate::updater) fn enqueue(&self, job: HttpJob) -> Result<(), UpdaterError> {
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?;
        tx.send(job)
            .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))
    }

    pub(in crate::updater) fn fetch_limited(
        &self,
        url: &Url,
        range: Option<(u64, u64)>,
        max_bytes: u64,
    ) -> Result<Vec<u8>, UpdaterError> {
        self.ensure_url(url)?;
        let (reply, rx) = mpsc::channel();
        self.enqueue(HttpJob::Bytes {
            url: url.as_str().to_owned(),
            range,
            max_bytes,
            reply,
        })?;
        rx.recv()
            .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?
    }
}
impl Drop for ReqwestUpdateTransport {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl UpdateTransport for ReqwestUpdateTransport {
    fn fetch_manifest(&self, endpoint: &Url) -> Result<String, UpdaterError> {
        let bytes = self.fetch_limited(endpoint, None, MAX_MANIFEST_BYTES)?;
        String::from_utf8(bytes)
            .map_err(|err| UpdaterError::Transport(format!("update manifest is not UTF-8: {err}")))
    }

    fn download_artifact(
        &self,
        url: &Url,
        on_progress: &dyn Fn(UpdateProgress),
    ) -> Result<Vec<u8>, UpdaterError> {
        self.ensure_url(url)?;
        let (events, rx) = mpsc::channel();
        self.enqueue(HttpJob::Artifact {
            url: url.as_str().to_owned(),
            events,
        })?;
        loop {
            match rx
                .recv()
                .map_err(|_| UpdaterError::Transport("updater HTTP worker stopped".to_owned()))?
            {
                ArtifactEvent::Progress(progress) => on_progress(progress),
                ArtifactEvent::Finished(result) => return result,
            }
        }
    }

    fn download_blockmap(&self, url: &Url) -> Result<Vec<u8>, UpdaterError> {
        self.fetch_limited(url, None, draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES)
    }

    fn download_ranges(
        &self,
        url: &Url,
        ranges: &[ByteRange],
    ) -> Result<Vec<Vec<u8>>, UpdaterError> {
        self.ensure_url(url)?;
        let mut bodies = Vec::with_capacity(ranges.len());
        for range in ranges {
            let bytes = self.fetch_limited(
                url,
                Some((range.start, range.end)),
                draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES,
            )?;
            let expected = range.len();
            if usize_to_u64(bytes.len()) != expected {
                return Err(UpdaterError::Transport(format!(
                    "range {}-{} returned {} bytes, expected {expected}",
                    range.start,
                    range.end,
                    bytes.len()
                )));
            }
            bodies.push(bytes);
        }
        Ok(bodies)
    }
}
