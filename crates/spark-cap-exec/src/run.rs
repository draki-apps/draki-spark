use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::Context;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::policy::{output_limit, timeout_duration, validate, validate_resolved_target};
use crate::resolve::resolve_program;
use crate::{ExecPolicy, ExecRequest};

/// Excess bytes discarded past `max_output_bytes` before killing a runaway infinite producer.
/// Large enough (256 KiB, >4x OS pipe buffer) that finite commands writing moderately past the
/// cap exit cleanly with their real status and drained `stderr`, while runaway loops (`yes`)
/// terminate in milliseconds.
const RUNAWAY_DISCARD_BYTES: usize = 256 * 1024;
const REAP_GRACE: Duration = Duration::from_millis(500);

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
    validate_resolved_target(&program, &req.args)?;
    let timeout = timeout_duration(req.timeout_ms);
    let mut child = spawn_child(&program, req, true)?;
    let stdout = child.stdout.take().context("missing stdout")?;
    let stderr = child.stderr.take().context("missing stderr")?;
    let label = req.program.clone();
    let outcome = {
        let work = collect_pipes(&mut child, stdout, stderr, limit);
        tokio::pin!(work);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => Err(anyhow::anyhow!("cancelled")),
            _ = tokio::time::sleep(timeout) => Err(anyhow::anyhow!("{label} timed out")),
            result = &mut work => result,
        }
    };
    if outcome.is_err() {
        kill_and_reap(&mut child).await;
    }
    outcome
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
    validate_resolved_target(&program, &req.args)?;
    let child = spawn_child(&program, req, false)?;
    tokio::spawn(async move {
        let mut child = child;
        let _ = child.wait().await;
    });
    Ok(())
}

async fn kill_and_reap(child: &mut Child) {
    let _ = child.start_kill();
    let _ = tokio::time::timeout(REAP_GRACE, child.wait()).await;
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

pub(crate) fn truncate_utf8(text: String, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text, false);
    }
    let mut end = limit;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), true)
}

pub(crate) fn decode_captured_utf8(mut raw: Vec<u8>, limit: usize, truncated: bool) -> String {
    if raw.len() > limit {
        raw.truncate(limit);
    }
    if truncated
        && let Err(err) = std::str::from_utf8(&raw)
        && err.error_len().is_none()
    {
        raw.truncate(err.valid_up_to());
    }
    let decoded = match String::from_utf8(raw) {
        Ok(valid) => valid,
        Err(err) => String::from_utf8_lossy(&err.into_bytes()).into_owned(),
    };
    truncate_utf8(decoded, limit).0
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

async fn collect_pipes<Out, ErrPipe>(
    child: &mut Child,
    stdout: Out,
    stderr: ErrPipe,
    limit: usize,
) -> anyhow::Result<ExecOutput>
where
    Out: AsyncRead + Unpin,
    ErrPipe: AsyncRead + Unpin,
{
    let discarded = AtomicUsize::new(0);
    let runaway = Notify::new();

    let wait_or_kill = async {
        tokio::select! {
            status = child.wait() => status,
            () = runaway.notified() => {
                let _ = child.start_kill();
                child.wait().await
            }
        }
    };

    let (out_res, err_res, status_res) = tokio::join!(
        drain_bounded_pipe(stdout, limit, &discarded, &runaway),
        drain_bounded_pipe(stderr, limit, &discarded, &runaway),
        wait_or_kill,
    );

    let (out_bytes, out_trunc) = out_res?;
    let (err_bytes, err_trunc) = err_res?;
    let status = status_res.context("wait for command")?;
    let truncated = out_trunc || err_trunc;

    Ok(ExecOutput {
        exit_code: status.code().unwrap_or(-1),
        ok: status.success(),
        stdout: decode_captured_utf8(out_bytes, limit, out_trunc),
        stderr: decode_captured_utf8(err_bytes, limit, err_trunc),
        truncated,
    })
}

async fn drain_bounded_pipe<R: AsyncRead + Unpin>(
    mut pipe: R,
    limit: usize,
    discarded: &AtomicUsize,
    runaway: &Notify,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut kept = Vec::with_capacity(limit.min(8192));
    let mut truncated = false;
    let mut scratch = [0u8; 8192];
    loop {
        if discarded.load(Ordering::Relaxed) >= RUNAWAY_DISCARD_BYTES {
            runaway.notify_waiters();
            break;
        }
        let read = pipe.read(&mut scratch).await?;
        if read == 0 {
            break;
        }
        let room = limit.saturating_sub(kept.len());
        if read <= room {
            kept.extend_from_slice(&scratch[..read]);
        } else {
            if room > 0 {
                kept.extend_from_slice(&scratch[..room]);
            }
            truncated = true;
            let extra = read - room;
            let prev = discarded.fetch_add(extra, Ordering::Relaxed);
            if prev.saturating_add(extra) >= RUNAWAY_DISCARD_BYTES {
                runaway.notify_waiters();
                break;
            }
        }
    }
    Ok((kept, truncated))
}

#[cfg(test)]
pub(crate) fn timeout_is_capped(requested: Option<u64>) -> Duration {
    timeout_duration(requested)
}

#[cfg(test)]
mod run_win_flag_tests {
    use super::{CREATE_NO_WINDOW, decode_captured_utf8, windows_creation_flags};

    #[test]
    fn captured_commands_set_create_no_window_while_detached_commands_keep_visible_window() {
        assert_eq!(windows_creation_flags(true), Some(CREATE_NO_WINDOW));
        assert_eq!(windows_creation_flags(true), Some(0x0800_0000));
        assert_eq!(windows_creation_flags(false), None);
    }

    #[test]
    fn decode_captured_utf8_drops_incomplete_trailing_multibyte_without_replacement_char() {
        // "你好" = [E4 BD A0, E5 A5 BD]; cutting at 5 bytes splits the second 3-byte char.
        let cut = "你好".as_bytes()[..5].to_vec();
        let decoded = decode_captured_utf8(cut, 5, true);
        assert_eq!(decoded, "你");
        assert!(decoded.len() <= 5);
        assert!(!decoded.contains('\u{FFFD}'));
    }
}
