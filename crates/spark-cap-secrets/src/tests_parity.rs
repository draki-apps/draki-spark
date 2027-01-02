//! Poison recovery, UTF-8/Unicode parity, cross-OS error normalization, and structural budget tests.

use crate::error::{classify_linux_failure, classify_macos_status, classify_windows_error};
use crate::tests_hardening::isolated_store;
use crate::{MemoryVault, SecretErrorKind, Unsupported, classify_error};

#[test]
fn poison_tolerant_vault_recovers_cleanly_after_thread_panic() {
    let vault = MemoryVault::new();
    vault
        .set_secret_utf8("dev.draki.spark.poison", "before", "pre-panic-secret")
        .unwrap();

    vault.poison_for_test();

    assert_eq!(vault.len(), 1);
    assert!(
        vault
            .has_secret("dev.draki.spark.poison", "before")
            .unwrap()
    );
    assert_eq!(
        vault
            .get_secret_utf8("dev.draki.spark.poison", "before")
            .unwrap()
            .as_deref(),
        Some("pre-panic-secret")
    );

    vault
        .set_secret_utf8("dev.draki.spark.poison", "before", "rotated-after-poison")
        .unwrap();
    vault
        .set_secret_utf8("dev.draki.spark.poison", "after", "new-after-poison")
        .unwrap();
    assert_eq!(vault.len(), 2);
    assert!(format!("{vault:?}").contains("entry_count: 2"));

    vault
        .delete_secret("dev.draki.spark.poison", "before")
        .unwrap();
    assert_eq!(
        vault
            .get_secret_utf8("dev.draki.spark.poison", "after")
            .unwrap()
            .as_deref(),
        Some("new-after-poison")
    );
    drop(vault);
}

#[test]
fn utf8_and_unicode_secret_round_trips_across_all_codecs() {
    let (_vault, store) = isolated_store();
    let unicode_secrets = [
        "",
        "密钥-🔑-👩‍💻-Spark-2027",
        "مرحبا-שלום-नमस्ते-こんにちは",
        "line-1\nline-2\r\ntab\tseparated\u{200d}zwj",
        "   leading and trailing spaces inside secret payload are preserved verbatim   ",
    ];

    for (idx, &secret) in unicode_secrets.iter().enumerate() {
        let account = format!("unicode-slot-{idx}");
        store
            .set_secret_utf8("dev.draki.spark.utf8", &account, secret, false)
            .unwrap();
        let fetched = store
            .get_secret_utf8("dev.draki.spark.utf8", &account)
            .unwrap();
        assert_eq!(fetched.as_deref(), Some(secret));

        let wire = crate::linux::encode_secret_payload(secret.as_bytes());
        let decoded = crate::linux::decode_secret_payload(wire).unwrap();
        assert_eq!(decoded.as_utf8().unwrap(), secret);
    }
}

#[test]
fn cross_os_error_mapping_normalizes_access_denied_and_unavailable_codes() {
    for code in [-128, -25293, -25308] {
        assert_eq!(
            classify_macos_status("read", code).kind(),
            SecretErrorKind::AccessDenied
        );
    }
    for code in [-25291, -34018] {
        assert_eq!(
            classify_macos_status("read", code).kind(),
            SecretErrorKind::BackendUnavailable
        );
    }
    assert_eq!(
        classify_macos_status("write", -50).kind(),
        SecretErrorKind::BackendFailure
    );

    for code in [5u32, 86, 1223, 1326, 0x8010_006E] {
        assert_eq!(
            classify_windows_error("read", code).kind(),
            SecretErrorKind::AccessDenied
        );
    }
    for code in [1062u32, 1312, 1722] {
        assert_eq!(
            classify_windows_error("write", code).kind(),
            SecretErrorKind::BackendUnavailable
        );
    }
    assert_eq!(
        classify_windows_error("delete", 87).kind(),
        SecretErrorKind::BackendFailure
    );

    for stderr in [
        "secret-tool: Cannot create an item in a locked collection",
        "org.freedesktop.DBus.Error.AccessDenied: Prompt dismissed",
        "Authentication cancelled by user",
    ] {
        assert_eq!(
            classify_linux_failure("store", Some(1), stderr).kind(),
            SecretErrorKind::AccessDenied,
            "{stderr}"
        );
    }
    for stderr in [
        "org.freedesktop.DBus.Error.ServiceUnknown: The name org.freedesktop.secrets was not provided",
        "Cannot autolaunch D-Bus without X11 $DISPLAY",
        "Could not connect: No such file or directory",
    ] {
        assert_eq!(
            classify_linux_failure("lookup", Some(1), stderr).kind(),
            SecretErrorKind::BackendUnavailable,
            "{stderr}"
        );
    }
    assert_eq!(
        classify_linux_failure("clear", Some(2), "").kind(),
        SecretErrorKind::BackendFailure
    );
    assert_eq!(
        classify_error(&anyhow::Error::new(Unsupported)),
        SecretErrorKind::Unsupported
    );
}

#[test]
fn every_source_file_respects_400_line_budget_and_hardening_hygiene() {
    let all_sources: &[(&str, &str, bool)] = &[
        ("acl.rs", include_str!("acl.rs"), true),
        ("error.rs", include_str!("error.rs"), true),
        ("keychain.rs", include_str!("keychain.rs"), true),
        ("lib.rs", include_str!("lib.rs"), true),
        ("linux.rs", include_str!("linux.rs"), true),
        ("linux_runner.rs", include_str!("linux_runner.rs"), true),
        ("secret.rs", include_str!("secret.rs"), true),
        ("store.rs", include_str!("store.rs"), true),
        ("vault.rs", include_str!("vault.rs"), true),
        ("windows.rs", include_str!("windows.rs"), true),
        ("tests.rs", include_str!("tests.rs"), false),
        (
            "tests_hardening.rs",
            include_str!("tests_hardening.rs"),
            false,
        ),
        ("tests_parity.rs", include_str!("tests_parity.rs"), false),
        (
            "tests_platform.rs",
            include_str!("tests_platform.rs"),
            false,
        ),
    ];

    let mac_home_prefix = format!("/{}s/", "User");
    let unix_home_prefix = format!("/{}/", "home");
    let dead_code_attr = format!("allow({})", "dead_code");

    for &(name, src, is_prod) in all_sources {
        let lines = src.lines().count();
        assert!(lines <= 400, "{name} exceeds 400 lines ({lines})");
        assert!(
            !src.contains(&mac_home_prefix),
            "{name} leaked macOS user directory prefix"
        );
        assert!(
            !src.contains(&unix_home_prefix),
            "{name} leaked Unix home directory prefix"
        );
        assert!(
            !src.contains(&dead_code_attr),
            "{name} contains forbidden {dead_code_attr}"
        );
        if is_prod {
            assert!(
                !src.contains(".unwrap()"),
                "{name} contains production .unwrap()"
            );
            assert!(
                !src.contains(".expect("),
                "{name} contains production .expect()"
            );
        }
    }
}
