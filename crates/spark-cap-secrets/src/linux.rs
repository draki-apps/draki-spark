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
pub(crate) const ENCODED_SECRET_PREFIX: &[u8] = b"spark-b64v1:";
const MAX_SECRET_OUTPUT_BYTES: usize = 64 * 1024;
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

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

/// Encodes arbitrary binary secret bytes into an ASCII `spark-b64v1:<base64>` [`SecretBytes`] buffer
/// so `secret-tool` (`libsecret`) never truncates interior NUL bytes or rejects non-UTF-8 payloads.
pub(crate) fn encode_secret_payload(secret: &[u8]) -> SecretBytes {
    let b64_len = secret.len().div_ceil(3) * 4;
    let mut out = Vec::with_capacity(ENCODED_SECRET_PREFIX.len() + b64_len);
    out.extend_from_slice(ENCODED_SECRET_PREFIX);
    for chunk in secret.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(B64_ALPHABET[(b0 >> 2) as usize]);
        out.push(B64_ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize]);
        out.push(if chunk.len() > 1 {
            B64_ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize]
        } else {
            b'='
        });
        out.push(if chunk.len() > 2 {
            B64_ALPHABET[(b2 & 0x3f) as usize]
        } else {
            b'='
        });
    }
    SecretBytes::new(out)
}

/// Transparently decodes `spark-b64v1:<base64>` payloads while returning legacy plain secrets unchanged.
pub(crate) fn decode_secret_payload(stored: SecretBytes) -> anyhow::Result<SecretBytes> {
    let Some(mut body) = stored.as_slice().strip_prefix(ENCODED_SECRET_PREFIX) else {
        return Ok(stored);
    };
    while let Some((&last, head)) = body.split_last() {
        if last == b'\n' || last == b'\r' {
            body = head;
        } else {
            break;
        }
    }
    if body.len() % 4 != 0 {
        anyhow::bail!("corrupt spark-b64v1 secret payload length");
    }
    let max_decoded = (body.len() / 4) * 3;
    let mut decoded = SecretBytes::zeroed(max_decoded);
    let mut write_pos = 0usize;
    let chunks = body.len() / 4;
    for (idx, quad) in body.as_chunks::<4>().0.iter().enumerate() {
        let is_last = idx + 1 == chunks;
        let pad = if quad[2] == b'=' && quad[3] == b'=' {
            2
        } else if quad[3] == b'=' {
            1
        } else {
            0
        };
        if pad > 0 && !is_last {
            anyhow::bail!("invalid interior padding in spark-b64v1 secret payload");
        }
        let v0 = b64_val(quad[0])?;
        let v1 = b64_val(quad[1])?;
        let v2 = if pad == 2 { 0 } else { b64_val(quad[2])? };
        let v3 = if pad >= 1 { 0 } else { b64_val(quad[3])? };
        let dst = decoded.as_mut_slice();
        dst[write_pos] = (v0 << 2) | (v1 >> 4);
        write_pos += 1;
        if pad < 2 {
            dst[write_pos] = (v1 << 4) | (v2 >> 2);
            write_pos += 1;
        }
        if pad == 0 {
            dst[write_pos] = (v2 << 6) | v3;
            write_pos += 1;
        }
    }
    let mut exact = SecretBytes::zeroed(write_pos);
    exact
        .as_mut_slice()
        .copy_from_slice(&decoded.as_slice()[..write_pos]);
    Ok(exact)
}

fn b64_val(byte: u8) -> anyhow::Result<u8> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => anyhow::bail!("invalid base64 byte in spark-b64v1 secret payload"),
    }
}

/// Interprets a completed `secret-tool lookup` exit status, stdout, and stderr.
pub(crate) fn parse_lookup_output(output: SecretToolOutput) -> anyhow::Result<Option<SecretBytes>> {
    if output.status.success() {
        return decode_secret_payload(output.stdout).map(Some);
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
    let encoded = encode_secret_payload(secret);
    let output = run_secret_command(
        SECRET_TOOL_BIN,
        &args,
        Some(encoded.as_slice()),
        SECRET_TOOL_TIMEOUT,
    )?;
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
