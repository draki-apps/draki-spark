use anyhow::Context;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use crate::policy::{output_limit, prepare, timeout_duration};
use crate::{ExecPolicy, ExecRequest};

/// Captured result of an allowlisted command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecOutput {
    pub exit_code: i32,
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

pub async fn exec_command(
    policy: &ExecPolicy,
    req: &ExecRequest,
    cancel: &CancellationToken,
) -> anyhow::Result<ExecOutput> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let program = prepare(policy, req)?;
    let timeout = timeout_duration(req.timeout_ms);
    let limit = output_limit(req.max_output_bytes);
    let child = spawn_child(&program, req, true)?;
    let label = req.program.clone();
    let work = collect(child, limit);
    tokio::pin!(work);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => anyhow::bail!("cancelled"),
        _ = tokio::time::sleep(timeout) => anyhow::bail!("{label} timed out"),
        result = &mut work => result,
    }
}

pub async fn spawn_detached(
    policy: &ExecPolicy,
    req: &ExecRequest,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let program = prepare(policy, req)?;
    let child = spawn_child(&program, req, false)?;
    tokio::spawn(async move {
        let mut child = child;
        let _ = child.wait().await;
    });
    Ok(())
}

fn spawn_child(
    program: &std::path::Path,
    req: &ExecRequest,
    capture: bool,
) -> anyhow::Result<Child> {
    let mut command = Command::new(program);
    command
        .args(&req.args)
        .kill_on_drop(capture)
        .stdin(std::process::Stdio::null());
    if capture {
        command
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
    } else {
        command
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
    if let Some(cwd) = &req.cwd {
        command.current_dir(cwd);
    }
    #[cfg(unix)]
    if !capture {
        command.process_group(0);
    }
    command
        .spawn()
        .with_context(|| format!("failed to run {}", program.display()))
}

async fn collect(mut child: Child, limit: usize) -> anyhow::Result<ExecOutput> {
    let mut stdout = child.stdout.take().context("missing stdout")?;
    let mut stderr = child.stderr.take().context("missing stderr")?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut out_done = false;
    let mut err_done = false;
    let mut truncated = false;
    let mut out_buf = [0u8; 8192];
    let mut err_buf = [0u8; 8192];
    while !out_done || !err_done {
        tokio::select! {
            biased;
            read = stdout.read(&mut out_buf), if !out_done => {
                truncated |= take_chunk(&mut out, &out_buf, read?, limit, &mut out_done);
            }
            read = stderr.read(&mut err_buf), if !err_done => {
                truncated |= take_chunk(&mut err, &err_buf, read?, limit, &mut err_done);
            }
        }
        if truncated {
            let _ = child.start_kill();
            break;
        }
    }
    drop(stdout);
    drop(stderr);
    let status = child.wait().await.context("wait for command")?;
    Ok(ExecOutput {
        exit_code: status.code().unwrap_or(-1),
        ok: status.success(),
        stdout: String::from_utf8_lossy(&out).into_owned(),
        stderr: String::from_utf8_lossy(&err).into_owned(),
        truncated,
    })
}

fn take_chunk(dst: &mut Vec<u8>, buf: &[u8], n: usize, limit: usize, done: &mut bool) -> bool {
    if n == 0 {
        *done = true;
        return false;
    }
    let chunk = &buf[..n];
    let room = limit.saturating_sub(dst.len());
    if chunk.len() > room {
        dst.extend_from_slice(&chunk[..room]);
        *done = true;
        return true;
    }
    dst.extend_from_slice(chunk);
    false
}

#[cfg(test)]
pub(crate) fn timeout_is_capped(requested: Option<u64>) -> std::time::Duration {
    timeout_duration(requested)
}
