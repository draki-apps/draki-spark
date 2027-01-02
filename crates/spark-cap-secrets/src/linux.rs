//! Linux GNOME Keyring / Freedesktop Secret Service backend via `secret-tool`.
//!
//! Secrets are piped exclusively over `stdin` (never `argv` or environment
//! variables), tagged with `application=dev.draki.spark`, `service=<service>`,
//! and `account=<account>`, and bounded by a 10-second timeout with child kill.

#![cfg_attr(not(any(target_os = "linux", all(test, unix))), allow(dead_code))]

use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::secret::SecretBytes;

pub(crate) const APPLICATION_ID: &str = "dev.draki.spark";
pub(crate) const SECRET_TOOL_BIN: &str = "secret-tool";
pub(crate) const SECRET_TOOL_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SECRET_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Debug)]
pub(crate) struct SecretToolOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: SecretBytes,
    pub(crate) stderr: String,
}

/// Validates a `secret-tool` attribute value against NUL/control characters and leading `-` option flags.
pub(crate) fn validate_secret_tool_attr(kind: &str, value: &str) -> anyhow::Result<()> {
    if value.is_empty() {
        anyhow::bail!("{kind} must not be empty");
    }
    if value.starts_with('-') {
        anyhow::bail!("{kind} must not start with '-'");
    }
    if value.chars().any(|ch| ch == '\0' || ch.is_control()) {
        anyhow::bail!("{kind} contains a NUL or control character");
    }
    if value.len() > 256 {
        anyhow::bail!("{kind} is too long");
    }
    Ok(())
}

/// Formats the human-readable GNOME Keyring item label without embedding any secret material.
pub(crate) fn format_item_label(service: &str, account: &str) -> String {
    format!("{APPLICATION_ID}:{service}:{account}")
}

/// Builds argv for `secret-tool store` (secret bytes are never placed in `argv`).
pub(crate) fn build_store_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_secret_tool_attr("service", service)?;
    validate_secret_tool_attr("account", account)?;
    let label = format!("--label={}", format_item_label(service, account));
    Ok(vec![
        "store".to_owned(),
        label,
        "application".to_owned(),
        APPLICATION_ID.to_owned(),
        "service".to_owned(),
        service.to_owned(),
        "account".to_owned(),
        account.to_owned(),
    ])
}

/// Builds argv for `secret-tool lookup`.
pub(crate) fn build_lookup_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_secret_tool_attr("service", service)?;
    validate_secret_tool_attr("account", account)?;
    Ok(vec![
        "lookup".to_owned(),
        "application".to_owned(),
        APPLICATION_ID.to_owned(),
        "service".to_owned(),
        service.to_owned(),
        "account".to_owned(),
        account.to_owned(),
    ])
}

/// Builds argv for `secret-tool clear`.
pub(crate) fn build_clear_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_secret_tool_attr("service", service)?;
    validate_secret_tool_attr("account", account)?;
    Ok(vec![
        "clear".to_owned(),
        "application".to_owned(),
        APPLICATION_ID.to_owned(),
        "service".to_owned(),
        service.to_owned(),
        "account".to_owned(),
        account.to_owned(),
    ])
}

/// Interprets a completed `secret-tool lookup` exit status, stdout, and stderr.
pub(crate) fn parse_lookup_output(output: SecretToolOutput) -> anyhow::Result<Option<SecretBytes>> {
    if output.status.success() {
        return Ok(Some(output.stdout));
    }
    let detail = output.stderr.trim();
    if output.status.code() == Some(1) && detail.is_empty() {
        return Ok(None);
    }
    if detail.is_empty() {
        anyhow::bail!("secret-tool lookup failed with {}", output.status);
    }
    anyhow::bail!("secret-tool lookup failed: {detail}");
}

/// Runs `program` with optional `stdin` secret bytes and a bounded timeout, killing the child on timeout.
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
            anyhow::bail!(
                "`{program}` is not installed (install `libsecret-tools` for GNOME Keyring / Secret Service support)"
            );
        }
        Err(err) => anyhow::bail!("failed to spawn `{program}`: {err}"),
    };

    let stdin_pipe = child.stdin.take();
    let stdin_payload = stdin_secret.map(|bytes| SecretBytes::new(bytes.to_vec()));
    let stdin_task = thread::spawn(move || -> std::io::Result<()> {
        if let (Some(mut pipe), Some(secret)) = (stdin_pipe, stdin_payload) {
            pipe.write_all(secret.as_slice())?;
            pipe.flush()?;
        }
        Ok(())
    });

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_task =
        thread::spawn(move || drain_secret_pipe(stdout_pipe, MAX_SECRET_OUTPUT_BYTES));
    let stderr_task = thread::spawn(move || drain_text_pipe(stderr_pipe, MAX_SECRET_OUTPUT_BYTES));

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
                anyhow::bail!("`{program}` timed out after {}s", timeout.as_secs());
            }
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdin_task.join();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                anyhow::bail!("failed while waiting for `{program}`: {err}");
            }
        }
    };

    let stdin_res = stdin_task
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("stdin writer thread panicked")));
    let stdout = stdout_task
        .join()
        .unwrap_or_else(|_| SecretBytes::new(Vec::new()));
    let stderr = stderr_task.join().unwrap_or_default();

    if status.success()
        && let Err(err) = stdin_res
    {
        anyhow::bail!("failed writing secret to `{program}` stdin: {err}");
    }

    Ok(SecretToolOutput {
        status,
        stdout,
        stderr,
    })
}

fn drain_secret_pipe(pipe: Option<impl Read>, max_bytes: usize) -> SecretBytes {
    let mut raw = Vec::new();
    let Some(mut pipe) = pipe else {
        return SecretBytes::new(raw);
    };
    let _ = (&mut pipe).take(max_bytes as u64).read_to_end(&mut raw);
    let secret = SecretBytes::new(raw);
    let mut discard = [0u8; 1024];
    while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {
        crate::secret::zeroize_slice(&mut discard);
    }
    crate::secret::zeroize_slice(&mut discard);
    secret
}

fn drain_text_pipe(pipe: Option<impl Read>, max_bytes: usize) -> String {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return String::new();
    };
    let _ = (&mut pipe).take(max_bytes as u64).read_to_end(&mut buf);
    if buf.len() >= max_bytes {
        let mut discard = [0u8; 1024];
        while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {}
    }
    String::from_utf8_lossy(&buf).into_owned()
}

#[cfg(target_os = "linux")]
fn refuse_interactive_test() {
    if !cfg!(test) {
        return;
    }
    panic!("refusing to touch GNOME Keyring / Secret Service from unit tests");
}

#[cfg(target_os = "linux")]
pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    refuse_interactive_test();
    let args = build_lookup_args(service, account)?;
    let output = run_secret_command(SECRET_TOOL_BIN, &args, None, SECRET_TOOL_TIMEOUT)?;
    parse_lookup_output(output)
}

#[cfg(target_os = "linux")]
pub(crate) fn has_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    Ok(get_secret(service, account)?.is_some())
}

#[cfg(target_os = "linux")]
pub(crate) fn set_secret(
    service: &str,
    account: &str,
    secret: &[u8],
    _require_biometry: bool,
) -> anyhow::Result<()> {
    refuse_interactive_test();
    let args = build_store_args(service, account)?;
    let output = run_secret_command(SECRET_TOOL_BIN, &args, Some(secret), SECRET_TOOL_TIMEOUT)?;
    if output.status.success() {
        return Ok(());
    }
    let detail = output.stderr.trim();
    if detail.is_empty() {
        anyhow::bail!("secret-tool store failed with {}", output.status);
    }
    anyhow::bail!("secret-tool store failed: {detail}");
}

#[cfg(target_os = "linux")]
pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    refuse_interactive_test();
    let args = build_clear_args(service, account)?;
    let output = run_secret_command(SECRET_TOOL_BIN, &args, None, SECRET_TOOL_TIMEOUT)?;
    if output.status.success() {
        return Ok(());
    }
    let detail = output.stderr.trim();
    if detail.is_empty() {
        anyhow::bail!("secret-tool clear failed with {}", output.status);
    }
    anyhow::bail!("secret-tool clear failed: {detail}");
}
