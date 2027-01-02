//! Cross-OS unit tests for Windows Credential Manager & Linux GNOME Keyring backends.

use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use crate::linux::{
    APPLICATION_ID, ENCODED_SECRET_PREFIX, SECRET_TOOL_TIMEOUT, build_clear_args,
    build_lookup_args, build_store_args, decode_secret_payload, encode_secret_payload,
    format_item_label, validate_secret_tool_attr,
};
#[cfg(unix)]
use crate::linux_runner::{drain_secret_pipe, parse_lookup_output, run_secret_command};
use crate::windows::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, TARGET_PREFIX,
    encode_wide_nul, extract_and_zeroize_raw_blob, format_target_name, validate_blob_len,
};
use crate::{SecretBytes, SecretErrorKind, SecretStore, Unsupported, classify_error};

#[test]
fn windows_target_key_formatting_and_wide_encoding() {
    assert_eq!(CRED_TYPE_GENERIC, 1);
    assert_eq!(CRED_PERSIST_LOCAL_MACHINE, 2);
    assert_eq!(TARGET_PREFIX, "dev.draki.spark");

    let target = format_target_name("dev.draki.spark.plugin.totp-vault", "vault").unwrap();
    assert_eq!(
        target,
        "dev.draki.spark:dev.draki.spark.plugin.totp-vault:vault"
    );

    let wide = encode_wide_nul(&target).unwrap();
    assert_eq!(*wide.last().unwrap(), 0u16, "must be NUL-terminated");
    let decoded = String::from_utf16(&wide[..wide.len() - 1]).unwrap();
    assert_eq!(decoded, target);

    // Unicode service/account round-trips cleanly through UTF-16.
    let unicode_target = format_target_name("plugin.notes", "工作密钥").unwrap();
    let unicode_wide = encode_wide_nul(&unicode_target).unwrap();
    assert_eq!(
        String::from_utf16(&unicode_wide[..unicode_wide.len() - 1]).unwrap(),
        "dev.draki.spark:plugin.notes:工作密钥"
    );

    // Percent-encoding `%` and `:` prevents delimiter collisions across service/account boundaries.
    let colon_svc = format_target_name("a:b", "c").unwrap();
    let colon_acc = format_target_name("a", "b:c").unwrap();
    let literal_pct = format_target_name("a%3Ab", "c").unwrap();
    assert_eq!(colon_svc, "dev.draki.spark:a%3Ab:c");
    assert_eq!(colon_acc, "dev.draki.spark:a:b%3Ac");
    assert_eq!(literal_pct, "dev.draki.spark:a%253Ab:c");
    assert_ne!(colon_svc, colon_acc);
    assert_ne!(colon_svc, literal_pct);
}

#[test]
fn windows_rejects_malformed_targets_interior_nuls_and_oversized_blobs() {
    for (service, account) in [
        ("", "vault"),
        ("svc", ""),
        (" svc", "vault"),
        ("svc", "vault "),
        ("-svc", "vault"),
        ("svc\0bad", "vault"),
        ("svc", "acc\nline"),
        ("svc\tctrl", "acc"),
    ] {
        let err = format_target_name(service, account).unwrap_err();
        assert_eq!(classify_error(&err), SecretErrorKind::InvalidIdentifier);
    }
    let long_svc = "w".repeat(257);
    assert!(format_target_name(&long_svc, "vault").is_err());
    assert!(encode_wide_nul("embedded\0nul").is_err());

    assert_eq!(validate_blob_len(0).unwrap(), 0);
    assert_eq!(
        validate_blob_len(CRED_MAX_CREDENTIAL_BLOB_SIZE).unwrap(),
        2560
    );
    let err = validate_blob_len(CRED_MAX_CREDENTIAL_BLOB_SIZE + 1).unwrap_err();
    assert_eq!(classify_error(&err), SecretErrorKind::PayloadTooLarge);
    assert!(err.to_string().contains("2560"), "{err}");
}

#[test]
fn windows_extract_and_zeroize_wipes_raw_credential_buffer_before_free() {
    let mut raw_cred_buf = b"JBSWY3DPEHPK3PXP-totp-master-key".to_vec();
    let secret = unsafe {
        extract_and_zeroize_raw_blob(raw_cred_buf.as_mut_ptr(), raw_cred_buf.len()).unwrap()
    };
    assert_eq!(secret.as_slice(), b"JBSWY3DPEHPK3PXP-totp-master-key");
    assert!(
        raw_cred_buf.iter().all(|&byte| byte == 0),
        "raw credential blob must be zeroized in place before CredFree"
    );

    let empty = unsafe { extract_and_zeroize_raw_blob(std::ptr::null_mut(), 0).unwrap() };
    assert!(empty.is_empty());

    let null_err = unsafe { extract_and_zeroize_raw_blob(std::ptr::null_mut(), 16).unwrap_err() };
    assert!(null_err.to_string().contains("null"), "{null_err}");
}

#[test]
fn linux_secret_tool_argv_encodes_attributes_and_never_embeds_secret() {
    assert_eq!(crate::linux::SECRET_TOOL_BIN, "secret-tool");
    assert_eq!(SECRET_TOOL_TIMEOUT, Duration::from_secs(10));
    assert_eq!(APPLICATION_ID, "dev.draki.spark");
    assert_eq!(
        format_item_label("dev.draki.spark.plugin.totp-vault", "vault"),
        "dev.draki.spark:dev.draki.spark.plugin.totp-vault:vault"
    );

    let store_args = build_store_args("dev.draki.spark.plugin.totp-vault", "vault").unwrap();
    assert_eq!(
        store_args,
        vec![
            "store",
            "--label=dev.draki.spark:dev.draki.spark.plugin.totp-vault:vault",
            "application",
            "dev.draki.spark",
            "service",
            "dev.draki.spark.plugin.totp-vault",
            "account",
            "vault",
        ]
    );

    let lookup_args = build_lookup_args("dev.draki.spark.plugin.ai", "api_key").unwrap();
    assert_eq!(
        lookup_args,
        vec![
            "lookup",
            "application",
            "dev.draki.spark",
            "service",
            "dev.draki.spark.plugin.ai",
            "account",
            "api_key",
        ]
    );

    let clear_args = build_clear_args("dev.draki.spark.plugin.ai", "api_key").unwrap();
    assert_eq!(
        clear_args,
        vec![
            "clear",
            "application",
            "dev.draki.spark",
            "service",
            "dev.draki.spark.plugin.ai",
            "account",
            "api_key",
        ]
    );
}

#[test]
fn linux_rejects_flag_injection_padding_control_chars_and_oversized_attributes() {
    for bad in [
        "",
        " padded",
        "padded ",
        "-flag",
        "--collection=login",
        "bad\0nul",
        "bad\nnewline",
        "\u{001b}esc",
    ] {
        assert!(
            validate_secret_tool_attr("account", bad).is_err(),
            "must reject {bad:?}"
        );
        assert!(build_store_args("svc", bad).is_err());
        assert!(build_lookup_args(bad, "acc").is_err());
        assert!(build_clear_args("svc", bad).is_err());
    }
    let too_long = "a".repeat(257);
    assert!(validate_secret_tool_attr("service", &too_long).is_err());
}

#[test]
fn linux_spark_b64v1_round_trips_binary_nul_and_preserves_legacy_plain_secrets() {
    let cases: &[&[u8]] = &[
        b"",
        b"\x00",
        b"\x00\xff",
        b"\x00\xff\xfe",
        b"sk-live-secret\nwith-second-line\x00\xff\xfe-aes-256-key\r\n",
        b"spark-b64v1:literal-user-secret-with-prefix",
    ];
    for &raw in cases {
        let wire = encode_secret_payload(raw);
        assert!(wire.as_slice().starts_with(ENCODED_SECRET_PREFIX));
        assert!(
            !wire.as_slice().contains(&0),
            "wire payload must be C-string safe"
        );
        assert!(std::str::from_utf8(wire.as_slice()).is_ok());
        let decoded = decode_secret_payload(wire).unwrap();
        assert_eq!(decoded.as_slice(), raw);
    }

    let legacy = SecretBytes::new(b"legacy-plain-utf8-token\nline2".to_vec());
    assert_eq!(
        decode_secret_payload(legacy).unwrap().as_slice(),
        b"legacy-plain-utf8-token\nline2"
    );
    for corrupt in [
        b"spark-b64v1:!!!".as_slice(),
        b"spark-b64v1:abc".as_slice(),
        b"spark-b64v1:ab==cd==".as_slice(),
    ] {
        let err = decode_secret_payload(SecretBytes::from_slice(corrupt)).unwrap_err();
        assert_eq!(classify_error(&err), SecretErrorKind::CorruptPayload);
    }
}

#[cfg(unix)]
#[test]
fn linux_secret_runner_pipes_stdin_detects_truncation_and_enforces_timeout() {
    let raw_secret = b"sk-live-secret\nwith-second-line\x00\xffbinary-key";
    let wire_secret = encode_secret_payload(raw_secret);
    assert!(!wire_secret.as_slice().contains(&0));
    let args = Vec::<String>::new();
    let echoed = run_secret_command(
        "/bin/cat",
        &args,
        Some(wire_secret.as_slice()),
        Duration::from_secs(2),
    )
    .expect("cat encoded stdin roundtrip");
    let parsed = parse_lookup_output(echoed).unwrap();
    assert_eq!(parsed.as_deref(), Some(raw_secret.as_slice()));

    let legacy_plain = b"legacy-keyring-password\nsecond-line";
    let legacy_echoed = run_secret_command(
        "/bin/cat",
        &args,
        Some(legacy_plain),
        Duration::from_secs(2),
    )
    .expect("cat legacy plain lookup");
    let legacy_parsed = parse_lookup_output(legacy_echoed).unwrap();
    assert_eq!(legacy_parsed.as_deref(), Some(legacy_plain.as_slice()));

    // Truncated pipe reads are explicitly flagged instead of returning partial secrets.
    let (exact, not_trunc) = drain_secret_pipe(Some(&b"0123456789"[..]), 10);
    assert!(!not_trunc);
    assert_eq!(exact.as_slice(), b"0123456789");
    let (clipped, is_trunc) = drain_secret_pipe(Some(&b"0123456789A"[..]), 10);
    assert!(is_trunc);
    assert_eq!(clipped.len(), 10);

    let false_bin = if std::path::Path::new("/usr/bin/false").exists() {
        "/usr/bin/false"
    } else {
        "/bin/false"
    };
    let not_found =
        run_secret_command(false_bin, &args, None, Duration::from_secs(2)).expect("false run");
    assert!(parse_lookup_output(not_found).unwrap().is_none());

    let started = Instant::now();
    let sleep_args = vec!["5".to_owned()];
    let err = run_secret_command(
        "/bin/sleep",
        &sleep_args,
        Some(b"secret"),
        Duration::from_millis(80),
    )
    .unwrap_err();
    assert_eq!(classify_error(&err), SecretErrorKind::BackendUnavailable);
    assert!(err.to_string().contains("timed out"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(2));

    let missing = run_secret_command(
        "/nonexistent/spark-secret-tool-missing",
        &args,
        None,
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert_eq!(
        classify_error(&missing),
        SecretErrorKind::BackendUnavailable
    );
    assert!(missing.to_string().contains("libsecret-tools"), "{missing}");
}

#[test]
fn secret_store_has_secret_tracks_memory_bdd_and_unsupported_backends() {
    let mem = SecretStore::memory();
    assert!(!mem.has_secret("dev.draki.spark.test.has", "token").unwrap());
    mem.set_secret("dev.draki.spark.test.has", "token", b"xyz", false)
        .unwrap();
    assert!(mem.has_secret("dev.draki.spark.test.has", "token").unwrap());
    mem.delete_secret("dev.draki.spark.test.has", "token")
        .unwrap();
    assert!(!mem.has_secret("dev.draki.spark.test.has", "token").unwrap());

    let unsupported = SecretStore::unsupported();
    let err = unsupported
        .has_secret("dev.draki.spark.test.has", "token")
        .unwrap_err();
    assert!(err.downcast_ref::<Unsupported>().is_some());

    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(b"ephemeral-totp-seed");
    let secret = SecretBytes::from(buf);
    assert_eq!(secret.len(), 19);
    drop(secret);
}
