//! Bounded, zeroizing subprocess runner for Linux `secret-tool`.

#[cfg(any(target_os = "linux", all(test, unix)))]
use std::io::{Read, Write};
#[cfg(any(target_os = "linux", all(test, unix)))]
use std::process::{Command, ExitStatus, Stdio};
#[cfg(any(target_os = "linux", all(test, unix)))]
use std::thread;
#[cfg(any(target_os = "linux", all(test, unix)))]
use std::time::{Duration, Instant};

#[cfg(any(target_os = "linux", all(test, unix)))]
use crate::error::{
    MAX_READ_SECRET_BYTES, SecretError, classify_linux_failure, sanitize_backend_detail,
};
#[cfg(any(target_os = "linux", all(test, unix)))]
use crate::linux::decode_secret_payload;
#[cfg(any(target_os = "linux", all(test, unix)))]
use crate::secret::{SecretBytes, zeroize_slice};

#[cfg(any(target_os = "linux", all(test, unix)))]
#[derive(Debug)]
pub(crate) struct SecretToolOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: SecretBytes,
    pub(crate) stdout_truncated: bool,
    pub(crate) stderr: String,
}

/// Interprets a completed `secret-tool lookup` exit status, stdout, and stderr.
#[cfg(any(target_os = "linux", all(test, unix)))]
pub(crate) fn parse_lookup_output(output: SecretToolOutput) -> anyhow::Result<Option<SecretBytes>> {
    if output.stdout_truncated {
        return Err(SecretError::PayloadTooLarge {
            len: MAX_READ_SECRET_BYTES + 1,
            max: MAX_READ_SECRET_BYTES,
        }
        .into());
    }
    if output.status.success() {
        return decode_secret_payload(output.stdout).map(Some);
    }
    let detail = output.stderr.trim();
    if output.status.code() == Some(1) && detail.is_empty() {
        return Ok(None);
    }
    Err(classify_linux_failure("lookup", output.status.code(), detail).into())
}

/// Runs `program` with optional `stdin` secret bytes and a bounded timeout, killing the child on timeout.
#[cfg(any(target_os = "linux", all(test, unix)))]
pub(crate) fn run_secret_command(
    program: &str,
    args: &[String],
    stdin_secret: Option<&[u8]>,
    timeout: Duration,
) -> anyhow::Result<SecretToolOutput> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(if stdin_secret.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(SecretError::BackendUnavailable {
                backend: "Linux Secret Service",
                detail: format!(
                    "`{program}` is not installed (install `libsecret-tools` for GNOME Keyring / Secret Service support)"
                ),
            }
            .into());
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(SecretError::AccessDenied {
                backend: "Linux Secret Service",
                operation: "spawn",
                detail: format!("permission denied spawning `{program}`"),
            }
            .into());
        }
        Err(err) => {
            return Err(SecretError::BackendUnavailable {
                backend: "Linux Secret Service",
                detail: format!(
                    "failed to spawn `{program}`: {}",
                    sanitize_backend_detail(&err.to_string())
                ),
            }
            .into());
        }
    };

    let stdin_pipe = child.stdin.take();
    let stdin_payload = stdin_secret.map(SecretBytes::from_slice);
    let stdin_task = thread::spawn(move || -> std::io::Result<()> {
        if let (Some(mut pipe), Some(secret)) = (stdin_pipe, stdin_payload) {
            pipe.write_all(secret.as_slice())?;
            pipe.flush()?;
        }
        Ok(())
    });

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task = thread::spawn(move || drain_secret_pipe(stdout_pipe, MAX_READ_SECRET_BYTES));
    let stderr_task = thread::spawn(move || drain_text_pipe(stderr_pipe, MAX_READ_SECRET_BYTES));

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdin_task.join();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                return Err(SecretError::BackendUnavailable {
                    backend: "Linux Secret Service",
                    detail: format!("`{program}` timed out after {}s", timeout.as_secs()),
                }
                .into());
            }
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdin_task.join();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                return Err(SecretError::BackendFailure {
                    backend: "Linux Secret Service",
                    operation: "wait",
                    detail: format!(
                        "failed while waiting for `{program}`: {}",
                        sanitize_backend_detail(&err.to_string())
                    ),
                }
                .into());
            }
        }
    };

    let stdin_res = stdin_task
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("stdin writer thread panicked")));
    let (stdout, stdout_truncated) = stdout_task
        .join()
        .unwrap_or_else(|_| (SecretBytes::new(Vec::new()), false));
    let stderr = stderr_task.join().unwrap_or_default();

    if status.success()
        && let Err(err) = stdin_res
    {
        return Err(SecretError::BackendFailure {
            backend: "Linux Secret Service",
            operation: "stdin",
            detail: format!(
                "failed writing secret to `{program}` stdin: {}",
                sanitize_backend_detail(&err.to_string())
            ),
        }
        .into());
    }

    Ok(SecretToolOutput {
        status,
        stdout,
        stdout_truncated,
        stderr,
    })
}

/// Drains secret stdout without leaving unzeroized copies in reallocated heap chunks or stack buffers.
#[cfg(any(target_os = "linux", all(test, unix)))]
pub(crate) fn drain_secret_pipe(pipe: Option<impl Read>, max_bytes: usize) -> (SecretBytes, bool) {
    struct StackChunk([u8; 1024]);
    impl Drop for StackChunk {
        fn drop(&mut self) {
            zeroize_slice(&mut self.0);
        }
    }

    let Some(mut pipe) = pipe else {
        return (SecretBytes::new(Vec::new()), false);
    };

    let mut chunk = StackChunk([0u8; 1024]);
    let mut buf = SecretBytes::zeroed(0);
    let mut used = 0usize;
    let mut truncated = false;

    loop {
        let read_len = match pipe.read(&mut chunk.0) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let remaining = max_bytes.saturating_sub(used);
        let to_copy = read_len.min(remaining);
        if to_copy < read_len {
            truncated = true;
        }
        if to_copy > 0 {
            let needed = used + to_copy;
            if needed > buf.len() {
                let next_cap = (buf.len().max(256) * 2).max(needed).min(max_bytes);
                let mut grown = SecretBytes::zeroed(next_cap);
                grown.as_mut_slice()[..used].copy_from_slice(&buf.as_slice()[..used]);
                buf = grown;
            }
            buf.as_mut_slice()[used..used + to_copy].copy_from_slice(&chunk.0[..to_copy]);
            used += to_copy;
        }
        zeroize_slice(&mut chunk.0[..read_len]);
    }

    let exact = SecretBytes::from_slice(&buf.as_slice()[..used]);
    (exact, truncated)
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn drain_text_pipe(pipe: Option<impl Read>, max_bytes: usize) -> String {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let _ = (&mut pipe).take(max_bytes as u64).read_to_end(&mut buf);
    if buf.len() >= max_bytes {
        let mut discard = [0u8; 1024];
        while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {
            zeroize_slice(&mut discard);
        }
        zeroize_slice(&mut discard);
    }
    String::from_utf8_lossy(&buf).into_owned()
}
