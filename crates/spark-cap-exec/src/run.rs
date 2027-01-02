use anyhow::Context;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio_util::sync::CancellationToken;

use crate::policy::{output_limit, resolve_program, timeout_duration, validate};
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
    validate(policy, req)?;
    let limit = output_limit(req.max_output_bytes);
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && let Some(stub) = fixture.match_exec(&req.program, &req.args)
    {
        return Ok(stub_to_output(stub, limit));
    }
    let program = resolve_program(policy, &req.program)?;
    let timeout = timeout_duration(req.timeout_ms);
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
    validate(policy, req)?;
    if let Some(fixture) = spark_core::bdd_fixture::active()
        && fixture.match_exec(&req.program, &req.args).is_some()
    {
        return Ok(());
    }
    let program = resolve_program(policy, &req.program)?;
    let child = spawn_child(&program, req, false)?;
    tokio::spawn(async move {
        let mut child = child;
        let _ = child.wait().await;
    });
    Ok(())
}

fn stub_to_output(stub: spark_core::bdd_fixture::ExecStubMatch, limit: usize) -> ExecOutput {
    let (stdout, out_trunc) = truncate_utf8(stub.stdout, limit);
    let (stderr, err_trunc) = truncate_utf8(stub.stderr, limit);
    ExecOutput {
        exit_code: stub.exit_code,
        ok: stub.exit_code == 0,
        stdout,
        stderr,
        truncated: out_trunc || err_trunc,
    }
}

fn truncate_utf8(text: String, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text, false);
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), true)
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn windows_creation_flags(capture: bool) -> Option<u32> {
    capture.then_some(CREATE_NO_WINDOW)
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
    #[cfg(windows)]
    if let Some(flags) = windows_creation_flags(capture) {
        command.creation_flags(flags);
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

#[cfg(test)]
mod run_win_flag_tests {
    use super::{CREATE_NO_WINDOW, windows_creation_flags};

    #[test]
    fn captured_commands_set_create_no_window_while_detached_commands_keep_visible_window() {
        assert_eq!(windows_creation_flags(true), Some(CREATE_NO_WINDOW));
        assert_eq!(windows_creation_flags(true), Some(0x0800_0000));
        assert_eq!(windows_creation_flags(false), None);
    }
}
