use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use draki_plugin_updater::{
    ByteRange as PluginByteRange, DEFAULT_MAX_ARTIFACT_BYTES, UpdateProgress, UpdateTransport,
    UpdaterError,
};
use updater_plus::ByteRange as UpdaterByteRange;
use url::Url;

use super::differential::MAX_BLOCKMAP_JSON_BYTES;
use super::engine::{RejectedReleaseUrl, release_url_allowed};
use super::http::{ArtifactEvent, HttpJob, HttpWorkerConfig, http_worker, usize_to_u64};

/// GitHub latest-download root for Spark release manifests and packages.
pub const DEFAULT_RELEASE_BASE_URL: &str =
    "https://github.com/draki-apps/spark/releases/latest/download";
pub(in crate::updater) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(in crate::updater) const READ_TIMEOUT: Duration = Duration::from_secs(30);
pub(in crate::updater) const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
pub(in crate::updater) const MAX_BLOCKMAP_BYTES: u64 = MAX_BLOCKMAP_JSON_BYTES;
pub(in crate::updater) const MAX_REDIRECT_HOPS: usize = 10;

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

pub(in crate::updater) fn validate_redirect_hop(
    previous: &[Url],
    target: &Url,
    allow_insecure_http: bool,
) -> Result<(), String> {
    if previous.len() >= MAX_REDIRECT_HOPS {
        return Err("too many update redirects".to_owned());
    }
    if previous.iter().any(|url| url.scheme() == "https") && target.scheme() != "https" {
        return Err(format!(
            "refusing redirect scheme downgrade from HTTPS to {}",
            target.scheme()
        ));
    }
    release_url_allowed(target, allow_insecure_http)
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
        Self::with_timeouts(version, https_only, CONNECT_TIMEOUT, READ_TIMEOUT)
    }

    pub(in crate::updater) fn with_timeouts(
        version: &str,
        https_only: bool,
        connect_timeout: Duration,
        read_timeout: Duration,
    ) -> Result<Self, UpdaterError> {
        let allow_insecure_http = !https_only;
        let client = reqwest::Client::builder()
            .user_agent(format!("draki-spark/{version}"))
            .connect_timeout(connect_timeout)
            .read_timeout(read_timeout)
            .https_only(https_only)
            .http1_only()
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if let Err(message) =
                    validate_redirect_hop(attempt.previous(), attempt.url(), allow_insecure_http)
                {
                    return attempt.error(RejectedReleaseUrl(message));
                }
                attempt.follow()
            }))
            .build()
            .map_err(|err| {
                UpdaterError::Transport(format!("failed to build HTTP client: {err}"))
            })?;
        let worker_cfg = HttpWorkerConfig {
            client,
            allow_insecure_http,
            read_timeout,
        };
        let (tx, rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("spark-updater-http".to_owned())
            .spawn(move || http_worker(worker_cfg, rx, ready_tx))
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

    pub(in crate::updater) fn download_updater_ranges(
        &self,
        url: &Url,
        ranges: &[UpdaterByteRange],
    ) -> Result<Vec<Vec<u8>>, UpdaterError> {
        self.download_byte_spans(
            url,
            ranges.iter().map(|range| (range.start, range.end)),
            ranges.len(),
        )
    }

    fn download_byte_spans(
        &self,
        url: &Url,
        spans: impl Iterator<Item = (u64, u64)>,
        capacity: usize,
    ) -> Result<Vec<Vec<u8>>, UpdaterError> {
        self.ensure_url(url)?;
        let mut bodies = Vec::with_capacity(capacity);
        let mut total_downloaded = 0u64;
        for (start, end) in spans {
            if end < start {
                return Err(UpdaterError::Transport(format!(
                    "invalid byte range {start}-{end}"
                )));
            }
            let expected = (end - start).checked_add(1).ok_or_else(|| {
                UpdaterError::Transport(format!("byte range {start}-{end} overflows u64"))
            })?;
            total_downloaded = total_downloaded.saturating_add(expected);
            if total_downloaded > DEFAULT_MAX_ARTIFACT_BYTES {
                return Err(UpdaterError::Transport(
                    "differential range download exceeds the configured limit".to_owned(),
                ));
            }
            let bytes = self.fetch_limited(url, Some((start, end)), DEFAULT_MAX_ARTIFACT_BYTES)?;
            if usize_to_u64(bytes.len()) != expected {
                return Err(UpdaterError::Transport(format!(
                    "range {start}-{end} returned {} bytes, expected {expected}",
                    bytes.len()
                )));
            }
            bodies.push(bytes);
        }
        Ok(bodies)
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
        self.fetch_limited(url, None, MAX_BLOCKMAP_BYTES)
    }

    fn download_ranges(
        &self,
        url: &Url,
        ranges: &[PluginByteRange],
    ) -> Result<Vec<Vec<u8>>, UpdaterError> {
        self.download_byte_spans(
            url,
            ranges.iter().map(|range| (range.start, range.end)),
            ranges.len(),
        )
    }
}
