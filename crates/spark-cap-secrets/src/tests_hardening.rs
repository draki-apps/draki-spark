//! Identifier bounds, payload size limits, secret redaction, and CRUD hardening tests.

use std::sync::OnceLock;

use crate::error::sanitize_backend_detail;
use crate::{
    IdentifierErrorReason, IdentifierField, MAX_IDENTIFIER_BYTES, MAX_SECRET_BYTES, MemoryVault,
    SecretBytes, SecretError, SecretErrorKind, SecretStore, classify_error,
};

pub(crate) const CANARY_SECRET: &str = "sk-live-SUPER-SENSITIVE-CANARY-99887766";

pub(crate) fn isolated_store() -> (&'static MemoryVault, SecretStore) {
    static VAULT: OnceLock<MemoryVault> = OnceLock::new();
    let vault = VAULT.get_or_init(MemoryVault::new);
    vault.clear();
    (vault, SecretStore::with_vault(vault))
}

#[test]
fn identifier_bounds_enforce_trim_control_hyphen_and_256_byte_limits() {
    let (_vault, store) = isolated_store();
    use IdentifierErrorReason::{ControlChar, Empty, LeadingHyphen, SurroundingWhitespace};
    use IdentifierField::{Account, Service};

    let invalid_cases: &[(&str, &str, IdentifierField, IdentifierErrorReason)] = &[
        ("", "acc", Service, Empty),
        ("svc", "", Account, Empty),
        (" svc", "acc", Service, SurroundingWhitespace),
        ("svc", "acc ", Account, SurroundingWhitespace),
        ("\u{00a0}svc", "acc", Service, SurroundingWhitespace),
        ("svc", "acc\u{3000}", Account, SurroundingWhitespace),
        ("-svc", "acc", Service, LeadingHyphen),
        ("svc", "--account", Account, LeadingHyphen),
        ("svc\0nul", "acc", Service, ControlChar),
        ("svc", "acc\u{0085}nel", Account, ControlChar),
        ("svc", "acc\u{009f}c1", Account, ControlChar),
    ];

    for &(svc, acc, expected_field, expected_reason) in invalid_cases {
        let err = store
            .set_secret(svc, acc, CANARY_SECRET.as_bytes(), false)
            .unwrap_err();
        assert_eq!(classify_error(&err), SecretErrorKind::InvalidIdentifier);
        assert_eq!(
            err.downcast_ref::<SecretError>(),
            Some(&SecretError::InvalidIdentifier {
                field: expected_field,
                reason: expected_reason,
            })
        );
        let rendered = format!("{err} | {err:?}");
        assert!(
            !rendered.contains(CANARY_SECRET),
            "leaked secret: {rendered}"
        );
    }

    // Even if a caller mistakenly passes secret material as an invalid identifier, errors never echo it.
    let accidental = format!(" {CANARY_SECRET} ");
    let err = store.get_secret("svc", &accidental).unwrap_err();
    let rendered = format!("{err} | {err:?}");
    assert!(
        !rendered.contains(CANARY_SECRET),
        "leaked identifier: {rendered}"
    );

    // Interior single ASCII spaces (e.g. "Application Support") and exact 256-byte labels succeed.
    let exact_ascii = "a".repeat(MAX_IDENTIFIER_BYTES);
    let exact_cjk = "密".repeat(85); // 85 * 3 = 255 UTF-8 bytes
    store
        .set_secret(
            "Spark App Support::dev.draki.spark",
            &exact_ascii,
            b"ok",
            false,
        )
        .unwrap();
    store
        .set_secret(&exact_cjk, "account-ok", b"ok-cjk", false)
        .unwrap();
    assert_eq!(
        store
            .get_secret(&exact_cjk, "account-ok")
            .unwrap()
            .as_deref(),
        Some(b"ok-cjk".as_slice())
    );

    // 257-byte ASCII and 258-byte CJK (86 * 3 bytes) fail deterministically.
    let over_ascii = "a".repeat(MAX_IDENTIFIER_BYTES + 1);
    let over_cjk = "密".repeat(86);
    for bad in [&over_ascii, &over_cjk] {
        let err = store.has_secret(bad, "acc").unwrap_err();
        assert_eq!(classify_error(&err), SecretErrorKind::InvalidIdentifier);
    }

    // `get_secret_with_legacy` validates `legacy_service` upfront even when primary `service` hits.
    let legacy_err = store
        .get_secret_with_legacy(&exact_cjk, Some(" padded-legacy "), "account-ok")
        .unwrap_err();
    assert_eq!(
        classify_error(&legacy_err),
        SecretErrorKind::InvalidIdentifier
    );
}

#[test]
fn payload_size_bounds_enforce_16_kib_limit_without_echoing_secret_bytes() {
    let (_vault, store) = isolated_store();

    store
        .set_secret("dev.draki.spark.bounds", "empty", b"", false)
        .unwrap();
    assert!(store.has_secret("dev.draki.spark.bounds", "empty").unwrap());
    assert_eq!(
        store
            .get_secret("dev.draki.spark.bounds", "empty")
            .unwrap()
            .as_deref(),
        Some(b"".as_slice())
    );

    let max_payload = vec![0x5Au8; MAX_SECRET_BYTES];
    store
        .set_secret("dev.draki.spark.bounds", "max16k", &max_payload, false)
        .unwrap();
    assert_eq!(
        store
            .get_secret("dev.draki.spark.bounds", "max16k")
            .unwrap()
            .as_deref(),
        Some(max_payload.as_slice())
    );

    let mut oversized = CANARY_SECRET.as_bytes().to_vec();
    oversized.resize(MAX_SECRET_BYTES + 1, b'X');
    for target_store in [store, SecretStore::new(), SecretStore::unsupported()] {
        let err = target_store
            .set_secret("dev.draki.spark.bounds", "oversized", &oversized, false)
            .unwrap_err();
        assert_eq!(classify_error(&err), SecretErrorKind::PayloadTooLarge);
        assert_eq!(
            err.downcast_ref::<SecretError>(),
            Some(&SecretError::PayloadTooLarge {
                len: MAX_SECRET_BYTES + 1,
                max: MAX_SECRET_BYTES,
            })
        );
        let rendered = format!("{err} | {err:?}");
        assert!(!rendered.contains(CANARY_SECRET));
        assert!(!rendered.contains("XXXX"));
    }
}

#[test]
fn debug_and_display_redact_secrets_across_buffers_vaults_and_error_paths() {
    let vault = MemoryVault::new();
    vault
        .set_secret_utf8("dev.draki.spark.redact", "api_key", CANARY_SECRET)
        .unwrap();

    let secret_buf = SecretBytes::from(CANARY_SECRET.to_owned());
    let slice_buf = SecretBytes::from(CANARY_SECRET);
    assert_eq!(secret_buf, slice_buf);

    let vault_dbg = format!("{vault:?}");
    let buf_dbg = format!("{secret_buf:?}");
    assert!(!vault_dbg.contains(CANARY_SECRET));
    assert!(!vault_dbg.contains("api_key"));
    assert!(vault_dbg.contains("entry_count: 1"), "{vault_dbg}");
    assert!(!buf_dbg.contains(CANARY_SECRET));
    assert!(buf_dbg.contains("REDACTED"), "{buf_dbg}");

    let mut mixed_non_utf8 = vec![0xFF, 0xFE];
    mixed_non_utf8.extend_from_slice(CANARY_SECRET.as_bytes());
    vault
        .set_secret("dev.draki.spark.redact", "binary", &mixed_non_utf8)
        .unwrap();

    let utf8_err = vault
        .get_secret_utf8("dev.draki.spark.redact", "binary")
        .unwrap_err();
    assert_eq!(classify_error(&utf8_err), SecretErrorKind::InvalidUtf8);
    let rendered_utf8_err = format!("{utf8_err} | {utf8_err:?}");
    assert!(!rendered_utf8_err.contains(CANARY_SECRET));
    assert!(!rendered_utf8_err.contains("255"));

    let encoded_wire = crate::linux::encode_secret_payload(CANARY_SECRET.as_bytes());
    let encoded_str = std::str::from_utf8(encoded_wire.as_slice()).unwrap();
    let noisy_stderr = format!("secret-tool: locked\x1b[31m payload={encoded_str}\nretry");
    let sanitized = sanitize_backend_detail(&noisy_stderr);
    assert!(sanitized.contains("spark-b64v1:[REDACTED]"), "{sanitized}");
    assert!(!sanitized.contains(&encoded_str["spark-b64v1:".len()..]));
    assert!(!sanitized.contains('\x1b'));
    assert!(!sanitized.contains('\n'));
}

#[test]
fn crud_overwrite_idempotent_delete_and_namespace_isolation() {
    let vault = MemoryVault::new();
    assert!(vault.is_empty());

    vault
        .delete_secret("dev.draki.spark.crud", "missing")
        .unwrap();
    assert!(!vault.has_secret("dev.draki.spark.crud", "missing").unwrap());
    assert!(
        vault
            .get_secret("dev.draki.spark.crud", "missing")
            .unwrap()
            .is_none()
    );

    vault
        .set_secret("dev.draki.spark.crud", "slot", b"v1-initial")
        .unwrap();
    assert_eq!(vault.len(), 1);
    assert_eq!(
        vault
            .get_secret("dev.draki.spark.crud", "slot")
            .unwrap()
            .as_deref(),
        Some(b"v1-initial".as_slice())
    );

    vault
        .set_secret("dev.draki.spark.crud", "slot", b"v2-rotated-key")
        .unwrap();
    assert_eq!(vault.len(), 1);
    assert_eq!(
        vault
            .get_secret("dev.draki.spark.crud", "slot")
            .unwrap()
            .as_deref(),
        Some(b"v2-rotated-key".as_slice())
    );

    vault.set_secret("a:b", "c", b"left").unwrap();
    vault.set_secret("a", "b:c", b"right").unwrap();
    assert_eq!(
        vault.get_secret("a:b", "c").unwrap().as_deref(),
        Some(b"left".as_slice())
    );
    assert_eq!(
        vault.get_secret("a", "b:c").unwrap().as_deref(),
        Some(b"right".as_slice())
    );

    vault.delete_secret("dev.draki.spark.crud", "slot").unwrap();
    vault.delete_secret("dev.draki.spark.crud", "slot").unwrap();
    assert!(!vault.has_secret("dev.draki.spark.crud", "slot").unwrap());
    assert_eq!(vault.len(), 2);

    vault.clear();
    assert!(vault.is_empty());
}
