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
use super::package::*;
use super::state::*;
use super::transport::*;

pub(in crate::updater) enum HttpJob {
    Bytes {
        url: String,
        range: Option<(u64, u64)>,
        max_bytes: u64,
        reply: Sender<Result<Vec<u8>, UpdaterError>>,
    },
    Artifact {
        url: String,
        events: Sender<ArtifactEvent>,
    },
}
pub(in crate::updater) enum ArtifactEvent {
    Progress(UpdateProgress),
    Finished(Result<Vec<u8>, UpdaterError>),
}
pub(in crate::updater) fn http_worker(
    client: reqwest::Client,
    rx: Receiver<HttpJob>,
    ready: Sender<Result<(), String>>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = ready.send(Err(format!("failed to build updater runtime: {err}")));
            return;
        }
    };
    if ready.send(Ok(())).is_err() {
        return;
    }
    while let Ok(job) = rx.recv() {
        runtime.block_on(execute_job(&client, job));
    }
}
pub(in crate::updater) async fn execute_job(client: &reqwest::Client, job: HttpJob) {
    match job {
        HttpJob::Bytes {
            url,
            range,
            max_bytes,
            reply,
        } => {
            let result = fetch_bytes(client, &url, range, max_bytes).await;
            let _ = reply.send(result);
        }
        HttpJob::Artifact { url, events } => {
            let result = fetch_artifact(client, &url, &events).await;
            let _ = events.send(ArtifactEvent::Finished(result));
        }
    }
}
pub(in crate::updater) async fn fetch_bytes(
    client: &reqwest::Client,
    url: &str,
    range: Option<(u64, u64)>,
    max_bytes: u64,
) -> Result<Vec<u8>, UpdaterError> {
    if let Some((start, end)) = range
        && end < start
    {
        return Err(UpdaterError::Transport(format!(
            "invalid byte range {start}-{end}"
        )));
    }
    let response = send_get(client, url, range).await?;
    ensure_success(&response, url)?;
    let status = response.status().as_u16();
    let body = read_capped(response, max_bytes).await?;
    let Some((start, end)) = range else {
        return Ok(body);
    };
    let expected = end - start + 1;
    if usize_to_u64(body.len()) == expected {
        return Ok(body);
    }
    if status == 200
        && let Some(slice) = slice_inclusive(&body, start, end)?
    {
        return Ok(slice);
    }
    Err(UpdaterError::Transport(format!(
        "range {start}-{end} returned {} bytes",
        body.len()
    )))
}
pub(in crate::updater) async fn fetch_artifact(
    client: &reqwest::Client,
    url: &str,
    events: &Sender<ArtifactEvent>,
) -> Result<Vec<u8>, UpdaterError> {
    let response = send_get(client, url, None).await?;
    ensure_success(&response, url)?;
    let declared = response.content_length().unwrap_or(0);
    if declared > draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES {
        return Err(UpdaterError::Transport(format!(
            "artifact of {declared} bytes exceeds the configured limit"
        )));
    }
    let mut response = response;
    let mut body = Vec::new();
    let mut downloaded = 0u64;
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                downloaded = downloaded.saturating_add(usize_to_u64(chunk.len()));
                if downloaded > draki_plugin_updater::DEFAULT_MAX_ARTIFACT_BYTES {
                    return Err(UpdaterError::Transport(
                        "artifact download exceeds the configured limit".to_owned(),
                    ));
                }
                body.extend_from_slice(&chunk);
                let total_bytes = if declared == 0 { downloaded } else { declared };
                let _ = events.send(ArtifactEvent::Progress(UpdateProgress {
                    downloaded_bytes: downloaded,
                    total_bytes,
                }));
            }
            Ok(None) => return Ok(body),
            Err(err) => return Err(UpdaterError::Transport(err.to_string())),
        }
    }
}
pub(in crate::updater) async fn send_get(
    client: &reqwest::Client,
    url: &str,
    range: Option<(u64, u64)>,
) -> Result<reqwest::Response, UpdaterError> {
    let mut request = client.get(url);
    if let Some((start, end)) = range {
        request = request.header("Range", format!("bytes={start}-{end}"));
    }
    request
        .send()
        .await
        .map_err(|err| UpdaterError::Transport(err.to_string()))
}
pub(in crate::updater) fn ensure_success(
    response: &reqwest::Response,
    url: &str,
) -> Result<(), UpdaterError> {
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(UpdaterError::Transport(format!("HTTP {status} for {url}")))
    }
}
pub(in crate::updater) async fn read_capped(
    mut response: reqwest::Response,
    max_bytes: u64,
) -> Result<Vec<u8>, UpdaterError> {
    if response.content_length().is_some_and(|len| len > max_bytes) {
        return Err(UpdaterError::Transport(format!(
            "response exceeds limit of {max_bytes} bytes"
        )));
    }
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let next = usize_to_u64(body.len()).saturating_add(usize_to_u64(chunk.len()));
                if next > max_bytes {
                    return Err(UpdaterError::Transport(format!(
                        "response exceeds limit of {max_bytes} bytes"
                    )));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(err) => return Err(UpdaterError::Transport(err.to_string())),
        }
    }
}
pub(in crate::updater) fn slice_inclusive(
    body: &[u8],
    start: u64,
    end: u64,
) -> Result<Option<Vec<u8>>, UpdaterError> {
    let start_index = u64_to_usize(start)?;
    let end_index = u64_to_usize(end)?;
    if end_index >= body.len() || start_index > end_index {
        return Ok(None);
    }
    Ok(Some(body[start_index..=end_index].to_vec()))
}
pub(in crate::updater) fn u64_to_usize(value: u64) -> Result<usize, UpdaterError> {
    usize::try_from(value).map_err(|_| {
        UpdaterError::Transport(format!("byte offset {value} is too large for this process"))
    })
}
pub(in crate::updater) fn usize_to_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
