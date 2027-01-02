//! Bounded async child runner for Linux interactive screenshot tools.

use std::process::Stdio;
use std::time::Duration;

use anyhow::Context;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::sync::CancellationToken;

const MAX_CHILD_PIPE_BYTES: usize = 64 * 1024;
const MAX_CHILD_DISCARD_BYTES: usize = 1024 * 1024;

pub(super) struct Collected {
    pub(super) status: std::process::ExitStatus,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) elapsed: Duration,
}

pub(super) enum ChildEnd {
    Finished(Collected),
    Cancelled(Vec<u8>),
    TimedOut,
    Missing,
}

pub(super) async fn run_child(
    command: &mut tokio::process::Command,
    cancel: &CancellationToken,
    timeout: Duration,
) -> anyhow::Result<ChildEnd> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ChildEnd::Missing);
        }
        Err(err) => return Err(err.into()),
    };
    let started = std::time::Instant::now();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task =
        tokio::spawn(
            async move { read_async_pipe_bounded(stdout_pipe, MAX_CHILD_PIPE_BYTES).await },
        );
    let stderr_task =
        tokio::spawn(
            async move { read_async_pipe_bounded(stderr_pipe, MAX_CHILD_PIPE_BYTES).await },
        );
    let status = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let partial = stdout_task.await.unwrap_or_default();
            stderr_task.abort();
            return Ok(ChildEnd::Cancelled(partial));
        }
        _ = tokio::time::sleep(timeout) => {
            stdout_task.abort();
            stderr_task.abort();
            let _ = child.start_kill();
            let _ = child.wait().await;
            return Ok(ChildEnd::TimedOut);
        }
        status = child.wait() => status.context("failed to wait for screenshot tool")?,
    };
    let stdout = stdout_task.await.unwrap_or_default();
    let stderr = stderr_task.await.unwrap_or_default();
    if cancel.is_cancelled() {
        return Ok(ChildEnd::Cancelled(stdout));
    }
    Ok(ChildEnd::Finished(Collected {
        status,
        stdout,
        stderr,
        elapsed: started.elapsed(),
    }))
}

async fn read_async_pipe_bounded<R: AsyncRead + Unpin>(pipe: Option<R>, cap: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return buf;
    };
    let _ = (&mut pipe)
        .take(cap.saturating_add(1) as u64)
        .read_to_end(&mut buf)
        .await;
    if buf.len() <= cap {
        return buf;
    }
    buf.truncate(cap);
    let mut scratch = [0u8; 8 * 1024];
    let mut discarded = 0usize;
    while discarded < MAX_CHILD_DISCARD_BYTES {
        match pipe.read(&mut scratch).await {
            Ok(0) | Err(_) => break,
            Ok(n) => discarded = discarded.saturating_add(n),
        }
    }
    buf
}
