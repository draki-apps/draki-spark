use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Context;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_COMMAND_OUTPUT_BYTES: usize = 512 * 1024;

pub(super) trait HotkeyCommands: Send + Sync {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String>;
    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String>;
    fn is_live(&self) -> bool;

    #[cfg(test)]
    fn recorded_calls(&self) -> Vec<Vec<String>> {
        Vec::new()
    }
}

pub(super) struct LiveCommands;

impl HotkeyCommands for LiveCommands {
    fn output(&self, program: &str, args: &[&str]) -> anyhow::Result<String> {
        command_output(program, args, None)
    }

    fn output_with_stdin(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
    ) -> anyhow::Result<String> {
        command_output(program, args, Some(stdin))
    }

    fn is_live(&self) -> bool {
        true
    }
}

struct KillOnDrop {
    child: Child,
    armed: bool,
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if !(self.armed) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn drain_bounded<R: Read + Send + 'static>(
    stream: Option<R>,
) -> Option<std::thread::JoinHandle<Vec<u8>>> {
    let stream = stream?;
    std::thread::Builder::new()
        .name("spark-hk-io".to_string())
        .spawn(move || {
            let mut buf = Vec::with_capacity(1024);
            let _ = stream
                .take(MAX_COMMAND_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
            buf
        })
        .ok()
}

pub(super) fn command_output(
    program: &str,
    args: &[&str],
    stdin_bytes: Option<&[u8]>,
) -> anyhow::Result<String> {
    let trimmed = program.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || args.iter().any(|a| a.contains('\0')) {
        anyhow::bail!("invalid command arguments");
    }
    let mut command = Command::new(trimmed);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin_bytes.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to spawn `{trimmed}` (utility unavailable)"))?;
    let out_handle = drain_bounded(child.stdout.take());
    let err_handle = drain_bounded(child.stderr.take());
    if let Some(bytes) = stdin_bytes
        && let Some(mut stdin) = child.stdin.take()
    {
        stdin
            .write_all(bytes)
            .with_context(|| format!("failed to write stdin for `{trimmed}`"))?;
    }
    let mut guard = KillOnDrop { child, armed: true };
    let start = Instant::now();
    let mut sleep_ms = 1_u64;
    let status = loop {
        if let Some(status) = guard
            .child
            .try_wait()
            .with_context(|| format!("failed to poll `{trimmed}`"))?
        {
            guard.armed = false;
            break status;
        }
        let elapsed = start.elapsed();
        if elapsed >= COMMAND_TIMEOUT {
            anyhow::bail!(
                "`{trimmed}` timed out after {}ms and was terminated",
                COMMAND_TIMEOUT.as_millis()
            );
        }
        std::thread::sleep(Duration::from_millis(sleep_ms).min(COMMAND_TIMEOUT - elapsed));
        sleep_ms = (sleep_ms * 2).min(15);
    };
    let stdout = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr);
        anyhow::bail!("`{trimmed}` failed with {status}: {}", stderr_text.trim());
    }
    String::from_utf8(stdout).context("command output was not utf-8")
}
