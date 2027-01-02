//! Cross-OS unit tests for Windows Credential Manager & Linux GNOME Keyring backends.

use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use crate::linux::{
    APPLICATION_ID, SECRET_TOOL_TIMEOUT, build_clear_args, build_lookup_args, build_store_args,
    format_item_label, validate_secret_tool_attr,
};
#[cfg(unix)]
use crate::linux::{parse_lookup_output, run_secret_command};
use crate::windows::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, TARGET_PREFIX,
    encode_wide_nul, extract_and_zeroize_raw_blob, format_target_name, validate_blob_len,
};
use crate::{SecretBytes, SecretStore, Unsupported};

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
}

#[test]
fn windows_rejects_malformed_targets_interior_nuls_and_oversized_blobs() {
    for (service, account) in [
        ("", "vault"),
        ("svc", ""),
        ("svc\0bad", "vault"),
        ("svc", "acc\nline"),
        ("svc\tctrl", "acc"),
    ] {
        assert!(format_target_name(service, account).is_err());
    }
    assert!(encode_wide_nul("embedded\0nul").is_err());

    assert_eq!(validate_blob_len(0).unwrap(), 0);
    assert_eq!(
        validate_blob_len(CRED_MAX_CREDENTIAL_BLOB_SIZE).unwrap(),
        2560
    );
    let err = validate_blob_len(CRED_MAX_CREDENTIAL_BLOB_SIZE + 1).unwrap_err();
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

    // Empty blob (0 bytes) succeeds even with null pointer and produces empty SecretBytes.
    let empty = unsafe { extract_and_zeroize_raw_blob(std::ptr::null_mut(), 0).unwrap() };
    assert!(empty.is_empty());

    // Non-zero length with null pointer returns an error instead of UB.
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
fn linux_rejects_flag_injection_control_chars_and_oversized_attributes() {
    for bad in [
        "",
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

#[cfg(unix)]
#[test]
fn linux_secret_runner_pipes_stdin_enforces_timeout_and_parses_lookup() {
    // 1. Secret piped over stdin (never in argv!) round-trips exact bytes without newline mangling.
    let raw_secret = b"sk-live-secret\nwith-second-line\x00binary";
    let args = Vec::<String>::new();
    let echoed = run_secret_command("/bin/cat", &args, Some(raw_secret), Duration::from_secs(2))
        .expect("cat stdin roundtrip");
    let parsed = parse_lookup_output(echoed).unwrap();
    assert_eq!(parsed.as_deref(), Some(raw_secret.as_slice()));

    // 2. Exit status 1 with empty stderr maps cleanly to Ok(None) (missing item in secret-tool).
    let false_bin = if std::path::Path::new("/usr/bin/false").exists() {
        "/usr/bin/false"
    } else {
        "/bin/false"
    };
    let not_found =
        run_secret_command(false_bin, &args, None, Duration::from_secs(2)).expect("false run");
    assert!(parse_lookup_output(not_found).unwrap().is_none());

    // 3. Hung subprocess is killed promptly on timeout.
    let started = Instant::now();
    let sleep_args = vec!["5".to_owned()];
    let err = run_secret_command(
        "/bin/sleep",
        &sleep_args,
        Some(b"secret"),
        Duration::from_millis(80),
    )
    .unwrap_err();
    assert!(err.to_string().contains("timed out"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(2));

    // 4. Missing binary gives an actionable libsecret-tools error.
    let missing = run_secret_command(
        "/nonexistent/spark-secret-tool-missing",
        &args,
        None,
        Duration::from_secs(1),
    )
    .unwrap_err();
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

    // SecretBytes clone + drop zeroizes without panicking on spare capacity.
    let mut buf = Vec::with_capacity(64);
    buf.extend_from_slice(b"ephemeral-totp-seed");
    let secret = SecretBytes::from(buf);
    assert_eq!(secret.len(), 19);
    drop(secret);
}
