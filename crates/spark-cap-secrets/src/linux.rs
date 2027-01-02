//! Linux GNOME Keyring / Freedesktop Secret Service argument & payload codec (`secret-tool`).
//!
//! Secrets are piped exclusively over `stdin` (never `argv` or environment
//! variables), tagged with `application=dev.draki.spark`, `service=<service>`,
//! and `account=<account>`, and encoded as `spark-b64v1:<base64>`.

#[cfg(any(target_os = "linux", test))]
use std::time::Duration;

#[cfg(any(target_os = "linux", test))]
use crate::error::{IdentifierField, SecretError, validate_identifier};
#[cfg(target_os = "linux")]
use crate::error::{classify_linux_failure, validate_secret_payload};
#[cfg(target_os = "linux")]
use crate::linux_runner::{parse_lookup_output, run_secret_command};
#[cfg(any(target_os = "linux", test))]
use crate::secret::SecretBytes;

#[cfg(any(target_os = "linux", test))]
pub(crate) const APPLICATION_ID: &str = "dev.draki.spark";
#[cfg(any(target_os = "linux", test))]
pub(crate) const SECRET_TOOL_BIN: &str = "secret-tool";
#[cfg(any(target_os = "linux", test))]
pub(crate) const SECRET_TOOL_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(any(target_os = "linux", test))]
pub(crate) const ENCODED_SECRET_PREFIX: &[u8] = b"spark-b64v1:";
#[cfg(any(target_os = "linux", test))]
const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Validates a `secret-tool` attribute value against empty, padded, NUL/control, leading `-`, and `> 256` byte bounds.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn validate_secret_tool_attr(kind: &str, value: &str) -> anyhow::Result<()> {
    let field = match kind {
        "service" => IdentifierField::Service,
        _ => IdentifierField::Account,
    };
    validate_identifier(field, value)?;
    Ok(())
}

/// Formats the human-readable GNOME Keyring item label without embedding any secret material.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn format_item_label(service: &str, account: &str) -> String {
    format!("{APPLICATION_ID}:{service}:{account}")
}

/// Builds argv for `secret-tool store` (secret bytes are never placed in `argv`).
#[cfg(any(target_os = "linux", test))]
pub(crate) fn build_store_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_identifier(IdentifierField::Service, service)?;
    validate_identifier(IdentifierField::Account, account)?;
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
#[cfg(any(target_os = "linux", test))]
pub(crate) fn build_lookup_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_identifier(IdentifierField::Service, service)?;
    validate_identifier(IdentifierField::Account, account)?;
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
#[cfg(any(target_os = "linux", test))]
pub(crate) fn build_clear_args(service: &str, account: &str) -> anyhow::Result<Vec<String>> {
    validate_identifier(IdentifierField::Service, service)?;
    validate_identifier(IdentifierField::Account, account)?;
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

/// Encodes arbitrary binary secret bytes directly into a pre-sized `spark-b64v1:<base64>` [`SecretBytes`]
/// buffer without intermediate `Vec` reallocations so `secret-tool` never truncates interior NUL bytes.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn encode_secret_payload(secret: &[u8]) -> SecretBytes {
    let b64_len = secret.len().div_ceil(3) * 4;
    let total_len = ENCODED_SECRET_PREFIX.len() + b64_len;
    let mut out = SecretBytes::zeroed(total_len);
    let dst = out.as_mut_slice();
    dst[..ENCODED_SECRET_PREFIX.len()].copy_from_slice(ENCODED_SECRET_PREFIX);
    let mut pos = ENCODED_SECRET_PREFIX.len();
    for chunk in secret.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        dst[pos] = B64_ALPHABET[(b0 >> 2) as usize];
        dst[pos + 1] = B64_ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize];
        dst[pos + 2] = if chunk.len() > 1 {
            B64_ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize]
        } else {
            b'='
        };
        dst[pos + 3] = if chunk.len() > 2 {
            B64_ALPHABET[(b2 & 0x3f) as usize]
        } else {
            b'='
        };
        pos += 4;
    }
    out
}

/// Transparently decodes `spark-b64v1:<base64>` payloads while returning legacy plain secrets unchanged.
#[cfg(any(target_os = "linux", test))]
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
        return Err(SecretError::CorruptPayload {
            detail: "spark-b64v1 payload length is not a multiple of 4",
        }
        .into());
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
            return Err(SecretError::CorruptPayload {
                detail: "spark-b64v1 payload contains interior padding",
            }
            .into());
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
    Ok(SecretBytes::from_slice(&decoded.as_slice()[..write_pos]))
}

#[cfg(any(target_os = "linux", test))]
fn b64_val(byte: u8) -> Result<u8, SecretError> {
    match byte {
        b'A'..=b'Z' => Ok(byte - b'A'),
        b'a'..=b'z' => Ok(byte - b'a' + 26),
        b'0'..=b'9' => Ok(byte - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(SecretError::CorruptPayload {
            detail: "invalid base64 character in spark-b64v1 payload",
        }),
    }
}

#[cfg(target_os = "linux")]
fn ensure_not_unit_test() -> Result<(), SecretError> {
    if cfg!(test) {
        return Err(SecretError::BackendUnavailable {
            backend: "Linux Secret Service",
            detail: "live GNOME Keyring / Secret Service access is disabled in unit tests"
                .to_owned(),
        });
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    ensure_not_unit_test()?;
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
    ensure_not_unit_test()?;
    validate_secret_payload(secret)?;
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
    Err(classify_linux_failure("store", output.status.code(), &output.stderr).into())
}

#[cfg(target_os = "linux")]
pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    ensure_not_unit_test()?;
    let args = build_clear_args(service, account)?;
    let output = run_secret_command(SECRET_TOOL_BIN, &args, None, SECRET_TOOL_TIMEOUT)?;
    if output.status.success() {
        return Ok(());
    }
    if output.status.code() == Some(1) && output.stderr.trim().is_empty() {
        return Ok(());
    }
    Err(classify_linux_failure("clear", output.status.code(), &output.stderr).into())
}
