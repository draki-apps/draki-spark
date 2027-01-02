use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use draki_plugin_updater::{DEFAULT_MAX_ARTIFACT_BYTES, UpdateProgress, UpdaterError};

use super::engine::release_url_allowed;

pub(in crate::updater) struct HttpWorkerConfig {
    pub(in crate::updater) client: reqwest::Client,
    pub(in crate::updater) allow_insecure_http: bool,
    pub(in crate::updater) read_timeout: Duration,
}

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
    config: HttpWorkerConfig,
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
        runtime.block_on(execute_job(&config, job));
    }
}

pub(in crate::updater) async fn execute_job(config: &HttpWorkerConfig, job: HttpJob) {
    match job {
        HttpJob::Bytes {
            url,
            range,
            max_bytes,
            reply,
        } => {
            let result = fetch_bytes(config, &url, range, max_bytes).await;
            let _ = reply.send(result);
        }
        HttpJob::Artifact { url, events } => {
            let result = fetch_artifact(config, &url, &events).await;
            let _ = events.send(ArtifactEvent::Finished(result));
        }
    }
}

pub(in crate::updater) async fn fetch_bytes(
    config: &HttpWorkerConfig,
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
    let response = send_get(config, url, range).await?;
    ensure_success(&response, url)?;
    let status = response.status().as_u16();
    let effective_max = match range {
        Some((start, end)) if status == 206 => (end - start + 1).min(max_bytes),
        _ => max_bytes,
    };
    let body = read_capped(response, effective_max, config.read_timeout).await?;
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
    config: &HttpWorkerConfig,
    url: &str,
    events: &Sender<ArtifactEvent>,
) -> Result<Vec<u8>, UpdaterError> {
    let response = send_get(config, url, None).await?;
    ensure_success(&response, url)?;
    let declared = response.content_length().unwrap_or(0);
    if declared > DEFAULT_MAX_ARTIFACT_BYTES {
        return Err(UpdaterError::Transport(format!(
            "artifact of {declared} bytes exceeds the configured limit"
        )));
    }
    let mut response = response;
    let initial_cap = usize::try_from(declared.min(64 * 1024)).unwrap_or(0);
    let mut body = Vec::with_capacity(initial_cap);
    let mut downloaded = 0u64;
    loop {
        let next_chunk = tokio::time::timeout(config.read_timeout, response.chunk())
            .await
            .map_err(|_| {
                UpdaterError::Transport(format!(
                    "update download timed out after {}ms without progress",
                    config.read_timeout.as_millis()
                ))
            })?;
        match next_chunk {
            Ok(Some(chunk)) => {
                downloaded = downloaded.saturating_add(usize_to_u64(chunk.len()));
                if downloaded > DEFAULT_MAX_ARTIFACT_BYTES {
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
            Err(err) => return Err(map_reqwest_error(&err, config.read_timeout)),
        }
    }
}

pub(in crate::updater) async fn send_get(
    config: &HttpWorkerConfig,
    url: &str,
    range: Option<(u64, u64)>,
) -> Result<reqwest::Response, UpdaterError> {
    let mut request = config.client.get(url);
    if let Some((start, end)) = range {
        request = request.header("Range", format!("bytes={start}-{end}"));
    }
    let response = tokio::time::timeout(config.read_timeout, request.send())
        .await
        .map_err(|_| {
            UpdaterError::Transport(format!(
                "update request to {url} timed out after {}ms",
                config.read_timeout.as_millis()
            ))
        })?
        .map_err(|err| map_reqwest_error(&err, config.read_timeout))?;
    release_url_allowed(response.url(), config.allow_insecure_http)
        .map_err(UpdaterError::Transport)?;
    Ok(response)
}

fn map_reqwest_error(err: &reqwest::Error, read_timeout: Duration) -> UpdaterError {
    if err.is_timeout() {
        UpdaterError::Transport(format!(
            "update response read timed out after {}ms: {err}",
            read_timeout.as_millis()
        ))
    } else {
        UpdaterError::Transport(err.to_string())
    }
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
    read_timeout: Duration,
) -> Result<Vec<u8>, UpdaterError> {
    let declared = response.content_length().unwrap_or(0);
    if declared > max_bytes {
        return Err(UpdaterError::Transport(format!(
            "response of {declared} bytes exceeds limit of {max_bytes} bytes"
        )));
    }
    let initial_cap = usize::try_from(declared.min(64 * 1024)).unwrap_or(0);
    let mut body = Vec::with_capacity(initial_cap);
    loop {
        let next_chunk = tokio::time::timeout(read_timeout, response.chunk())
            .await
            .map_err(|_| {
                UpdaterError::Transport(format!(
                    "update response read timed out after {}ms",
                    read_timeout.as_millis()
                ))
            })?;
        match next_chunk {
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
            Err(err) => return Err(map_reqwest_error(&err, read_timeout)),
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
