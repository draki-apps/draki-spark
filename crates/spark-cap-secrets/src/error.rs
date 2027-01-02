//! Typed, secret-redacted errors, bounds validation, and cross-OS error normalization.

use std::fmt;

use crate::acl::Unsupported;

/// Maximum allowed UTF-8 byte length for `service` and `account` identifiers.
pub const MAX_IDENTIFIER_BYTES: usize = 256;

/// Maximum allowed byte length for a secret payload written via [`crate::SecretStore`].
pub const MAX_SECRET_BYTES: usize = 16 * 1024;

/// Upper bound on secret bytes read back from an OS backend to prevent unbounded allocations.
#[cfg(any(target_os = "macos", target_os = "linux", all(test, unix)))]
pub(crate) const MAX_READ_SECRET_BYTES: usize = 64 * 1024;

/// Which identifier parameter failed validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierField {
    Service,
    Account,
}

impl IdentifierField {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Service => "service",
            Self::Account => "account",
        }
    }
}

impl fmt::Display for IdentifierField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Structural reason an identifier was rejected (never echoes raw identifier text).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierErrorReason {
    Empty,
    ControlChar,
    SurroundingWhitespace,
    LeadingHyphen,
    TooLong { len: usize, max: usize },
}

/// Normalized cross-platform error category for secret operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretErrorKind {
    InvalidIdentifier,
    PayloadTooLarge,
    InvalidUtf8,
    CorruptPayload,
    AccessDenied,
    BackendUnavailable,
    Unsupported,
    BackendFailure,
}

/// Redacted, typed error for secret storage operations.
///
/// Never stores or formats raw secret bytes or untrusted identifier values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    InvalidIdentifier {
        field: IdentifierField,
        reason: IdentifierErrorReason,
    },
    PayloadTooLarge {
        len: usize,
        max: usize,
    },
    InvalidUtf8,
    CorruptPayload {
        detail: &'static str,
    },
    AccessDenied {
        backend: &'static str,
        operation: &'static str,
        detail: String,
    },
    BackendUnavailable {
        backend: &'static str,
        detail: String,
    },
    Unsupported(Unsupported),
    BackendFailure {
        backend: &'static str,
        operation: &'static str,
        detail: String,
    },
}

impl SecretError {
    #[must_use]
    pub const fn kind(&self) -> SecretErrorKind {
        match self {
            Self::InvalidIdentifier { .. } => SecretErrorKind::InvalidIdentifier,
            Self::PayloadTooLarge { .. } => SecretErrorKind::PayloadTooLarge,
            Self::InvalidUtf8 => SecretErrorKind::InvalidUtf8,
            Self::CorruptPayload { .. } => SecretErrorKind::CorruptPayload,
            Self::AccessDenied { .. } => SecretErrorKind::AccessDenied,
            Self::BackendUnavailable { .. } => SecretErrorKind::BackendUnavailable,
            Self::Unsupported(_) => SecretErrorKind::Unsupported,
            Self::BackendFailure { .. } => SecretErrorKind::BackendFailure,
        }
    }
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentifier { field, reason } => match reason {
                IdentifierErrorReason::Empty => write!(f, "{field} must not be empty"),
                IdentifierErrorReason::ControlChar => {
                    write!(f, "{field} contains a NUL or control character")
                }
                IdentifierErrorReason::SurroundingWhitespace => {
                    write!(f, "{field} must not have leading or trailing whitespace")
                }
                IdentifierErrorReason::LeadingHyphen => {
                    write!(f, "{field} must not start with '-'")
                }
                IdentifierErrorReason::TooLong { len, max } => {
                    write!(f, "{field} is too long ({len} > {max} bytes)")
                }
            },
            Self::PayloadTooLarge { len, max } => {
                write!(f, "secret payload exceeds limit ({len} > {max} bytes)")
            }
            Self::InvalidUtf8 => f.write_str("secret is not valid UTF-8"),
            Self::CorruptPayload { detail } => {
                write!(f, "corrupt stored secret payload: {detail}")
            }
            Self::AccessDenied {
                backend,
                operation,
                detail,
            } => write!(f, "{backend} {operation} access denied: {detail}"),
            Self::BackendUnavailable { backend, detail } => {
                write!(f, "{backend} unavailable: {detail}")
            }
            Self::Unsupported(inner) => fmt::Display::fmt(inner, f),
            Self::BackendFailure {
                backend,
                operation,
                detail,
            } => write!(f, "{backend} {operation} failed: {detail}"),
        }
    }
}

impl std::error::Error for SecretError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unsupported(inner) => Some(inner),
            _ => None,
        }
    }
}

/// Constructs an [`anyhow::Error`] that downcasts to both [`Unsupported`] and [`SecretError`].
#[must_use]
pub(crate) fn unsupported_error() -> anyhow::Error {
    anyhow::Error::new(Unsupported).context(SecretError::Unsupported(Unsupported))
}

/// Extracts the normalized [`SecretErrorKind`] from an [`anyhow::Error`].
#[must_use]
pub fn classify_error(err: &anyhow::Error) -> SecretErrorKind {
    if let Some(typed) = err.downcast_ref::<SecretError>() {
        return typed.kind();
    }
    if err.downcast_ref::<Unsupported>().is_some() {
        return SecretErrorKind::Unsupported;
    }
    SecretErrorKind::BackendFailure
}

/// Validates a `service` or `account` identifier across all platforms.
///
/// Enforces: non-empty, no NUL or control characters, no leading/trailing whitespace,
/// no leading `'-'` option-flag prefix, and UTF-8 byte length `<= 256`.
pub(crate) fn validate_identifier(field: IdentifierField, value: &str) -> Result<(), SecretError> {
    if value.is_empty() {
        return Err(SecretError::InvalidIdentifier {
            field,
            reason: IdentifierErrorReason::Empty,
        });
    }
    if value.chars().any(|ch| ch == '\0' || ch.is_control()) {
        return Err(SecretError::InvalidIdentifier {
            field,
            reason: IdentifierErrorReason::ControlChar,
        });
    }
    if value.trim() != value {
        return Err(SecretError::InvalidIdentifier {
            field,
            reason: IdentifierErrorReason::SurroundingWhitespace,
        });
    }
    if value.starts_with('-') {
        return Err(SecretError::InvalidIdentifier {
            field,
            reason: IdentifierErrorReason::LeadingHyphen,
        });
    }
    if value.len() > MAX_IDENTIFIER_BYTES {
        return Err(SecretError::InvalidIdentifier {
            field,
            reason: IdentifierErrorReason::TooLong {
                len: value.len(),
                max: MAX_IDENTIFIER_BYTES,
            },
        });
    }
    Ok(())
}

/// Validates secret payload length against [`MAX_SECRET_BYTES`] (`16 KiB`).
pub(crate) fn validate_secret_payload(secret: &[u8]) -> Result<(), SecretError> {
    if secret.len() > MAX_SECRET_BYTES {
        return Err(SecretError::PayloadTooLarge {
            len: secret.len(),
            max: MAX_SECRET_BYTES,
        });
    }
    Ok(())
}

/// Maps macOS Security.framework `OSStatus` codes to normalized [`SecretError`] variants.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn classify_macos_status(operation: &'static str, status: i32) -> SecretError {
    const BACKEND: &str = "macOS keychain";
    match status {
        -128 => SecretError::AccessDenied {
            backend: BACKEND,
            operation,
            detail: format!("user canceled authentication (status {status})"),
        },
        -25293 => SecretError::AccessDenied {
            backend: BACKEND,
            operation,
            detail: format!("authentication or ACL check failed (status {status})"),
        },
        -25308 => SecretError::AccessDenied {
            backend: BACKEND,
            operation,
            detail: format!("user interaction not allowed or keychain locked (status {status})"),
        },
        -25291 => SecretError::BackendUnavailable {
            backend: BACKEND,
            detail: format!("no keychain available (status {status})"),
        },
        -34018 => SecretError::BackendUnavailable {
            backend: BACKEND,
            detail: format!("missing Data Protection Keychain entitlement (status {status})"),
        },
        _ => SecretError::BackendFailure {
            backend: BACKEND,
            operation,
            detail: format!("OSStatus {status}"),
        },
    }
}

/// Maps Win32 `advapi32` Credential Manager error codes to normalized [`SecretError`] variants.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn classify_windows_error(operation: &'static str, code: u32) -> SecretError {
    const BACKEND: &str = "Windows Credential Manager";
    match code {
        5 | 86 | 1223 | 1326 | 0x8010_006E => SecretError::AccessDenied {
            backend: BACKEND,
            operation,
            detail: format!("win32 error {code}"),
        },
        1062 | 1312 | 1722 => SecretError::BackendUnavailable {
            backend: BACKEND,
            detail: format!("no active logon session or credential service (win32 error {code})"),
        },
        _ => SecretError::BackendFailure {
            backend: BACKEND,
            operation,
            detail: format!("win32 error {code}"),
        },
    }
}

/// Maps Linux `secret-tool` / Freedesktop Secret Service stderr & exit codes to [`SecretError`].
#[cfg(any(target_os = "linux", test))]
pub(crate) fn classify_linux_failure(
    operation: &'static str,
    exit_code: Option<i32>,
    raw_stderr: &str,
) -> SecretError {
    const BACKEND: &str = "Linux Secret Service";
    let detail = sanitize_backend_detail(raw_stderr);
    let lower = detail.to_ascii_lowercase();
    if lower.contains("locked")
        || lower.contains("dismissed")
        || lower.contains("accessdenied")
        || lower.contains("permission denied")
        || lower.contains("authentication")
        || lower.contains("cancelled")
        || lower.contains("canceled")
    {
        return SecretError::AccessDenied {
            backend: BACKEND,
            operation,
            detail,
        };
    }
    if lower.contains("serviceunknown")
        || lower.contains("autolaunch")
        || lower.contains("dbus")
        || lower.contains("org.freedesktop.secrets")
        || lower.contains("cannot connect")
        || lower.contains("could not connect")
    {
        return SecretError::BackendUnavailable {
            backend: BACKEND,
            detail,
        };
    }
    let summary = if detail.is_empty() {
        match exit_code {
            Some(code) => format!("secret-tool exited with code {code}"),
            None => "secret-tool terminated by signal".to_owned(),
        }
    } else {
        detail
    };
    SecretError::BackendFailure {
        backend: BACKEND,
        operation,
        detail: summary,
    }
}

/// Redacts any accidental `spark-b64v1:` wire payload, strips control chars, and bounds stderr length.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn sanitize_backend_detail(raw: &str) -> String {
    const PREFIX: &str = "spark-b64v1:";
    const MAX_CHARS: usize = 256;

    let mut redacted = String::with_capacity(raw.len().min(MAX_CHARS));
    let mut rest = raw;
    while let Some(pos) = rest.find(PREFIX) {
        redacted.push_str(&rest[..pos]);
        redacted.push_str("spark-b64v1:[REDACTED]");
        let after = &rest[pos + PREFIX.len()..];
        let token_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            .count();
        rest = &after[token_len..];
    }
    redacted.push_str(rest);

    let mut cleaned = String::with_capacity(redacted.len().min(MAX_CHARS));
    let mut prev_space = true;
    let mut count = 0usize;
    let mut truncated = false;
    for ch in redacted.chars() {
        let mapped = if ch == '\0' || ch.is_control() || ch.is_whitespace() {
            ' '
        } else {
            ch
        };
        if mapped == ' ' {
            if prev_space {
                continue;
            }
            prev_space = true;
        } else {
            prev_space = false;
        }
        if count >= MAX_CHARS {
            truncated = true;
            break;
        }
        cleaned.push(mapped);
        count += 1;
    }
    let trimmed = cleaned.trim_end();
    let mut out = trimmed.to_owned();
    if truncated {
        out.push_str("...");
    }
    out
}
