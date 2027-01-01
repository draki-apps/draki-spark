use crate::{SEC_ACCESS_USER_PRESENCE, SecretStore, Unsupported, biometric_or_passcode_flags};

#[test]
fn acl_is_biometry_or_passcode() {
    let flags = biometric_or_passcode_flags();
    assert_eq!(flags & SEC_ACCESS_USER_PRESENCE, 0);
    assert_ne!(flags & (1 << 3), 0, "biometry current set");
    assert_ne!(flags & (1 << 4), 0, "device passcode");
    assert_ne!(flags & (1 << 14), 0, "or");
}

#[test]
fn rejects_empty_nul_and_control_labels_without_keychain() {
    let store = SecretStore::new();
    for (service, account) in [
        ("", "account"),
        ("service", ""),
        ("bad\nname", "account"),
        ("service", "bad\taccount"),
        ("service", "\u{007f}"),
    ] {
        let err = store
            .set_secret(service, account, b"secret", true)
            .unwrap_err();
        assert!(
            err.to_string().contains("empty") || err.to_string().contains("control"),
            "{err}"
        );
        assert!(err.downcast_ref::<Unsupported>().is_none());
    }
    let too_long = "s".repeat(257);
    let err = store.get_secret(&too_long, "account").unwrap_err();
    assert!(err.to_string().contains("too long"), "{err}");
}

#[test]
fn unsupported_backend_does_not_prompt() {
    let store = SecretStore::unsupported();
    assert!(!store.is_biometric_supported());
    let err = store.get_secret("spark.cap", "account").unwrap_err();
    assert!(err.downcast_ref::<Unsupported>().is_some(), "{err}");
    let err = store
        .set_secret("spark.cap", "account", b"secret", false)
        .unwrap_err();
    assert!(err.downcast_ref::<Unsupported>().is_some(), "{err}");
    let err = store.delete_secret("spark.cap", "account").unwrap_err();
    assert!(err.downcast_ref::<Unsupported>().is_some(), "{err}");
}

#[test]
fn platform_biometric_flag_matches_the_os() {
    let store = SecretStore::new();
    assert_eq!(store.is_biometric_supported(), cfg!(target_os = "macos"));
}

#[test]
fn legacy_secret_is_copied_into_the_current_service() {
    let store = SecretStore::memory();
    store
        .set_secret("dev.draki.spark.totp", "vault", b"legacy-key", true)
        .unwrap();
    let first = store
        .get_secret_with_legacy(
            "dev.draki.spark.plugin.totp-vault",
            Some("dev.draki.spark.totp"),
            "vault",
        )
        .unwrap();
    assert_eq!(first.as_deref(), Some(b"legacy-key".as_slice()));
    assert_eq!(
        store
            .get_secret("dev.draki.spark.plugin.totp-vault", "vault")
            .unwrap()
            .as_deref(),
        Some(b"legacy-key".as_slice())
    );
    store
        .set_secret(
            "dev.draki.spark.plugin.totp-vault",
            "vault",
            b"current",
            false,
        )
        .unwrap();
    store
        .set_secret("dev.draki.spark.totp", "vault", b"stale", false)
        .unwrap();
    let current = store
        .get_secret_with_legacy(
            "dev.draki.spark.plugin.totp-vault",
            Some("dev.draki.spark.totp"),
            "vault",
        )
        .unwrap();
    assert_eq!(current.as_deref(), Some(b"current".as_slice()));
    assert_eq!(
        store
            .get_secret("dev.draki.spark.totp", "vault")
            .unwrap()
            .as_deref(),
        Some(b"stale".as_slice())
    );
    assert!(
        store
            .get_secret_with_legacy("dev.draki.spark.plugin.other", None, "missing")
            .unwrap()
            .is_none()
    );
}

#[test]
fn legacy_lookup_on_the_unsupported_backend_does_not_prompt() {
    let store = SecretStore::unsupported();
    let err = store
        .get_secret_with_legacy("dev.draki.spark.plugin.totp-vault", Some("old"), "vault")
        .unwrap_err();
    assert!(err.downcast_ref::<Unsupported>().is_some(), "{err}");
}

#[test]
fn bdd_fixture_serves_secrets_in_memory_without_keychain() {
    use std::collections::BTreeMap;

    use spark_core::bdd_fixture::{BddFixture, with_test_fixture};

    let mut seeded = BTreeMap::new();
    seeded.insert(
        "dev.draki.spark.totp/master".to_owned(),
        "seeded-secret".to_owned(),
    );
    let fixture = BddFixture {
        secrets: Some(seeded),
        ..BddFixture::default()
    };

    with_test_fixture(fixture, || {
        let store = SecretStore::new();
        assert!(store.is_biometric_supported());
        let migrated = store
            .get_secret_with_legacy(
                "dev.draki.spark.plugin.totp-vault",
                Some("dev.draki.spark.totp"),
                "master",
            )
            .unwrap();
        assert_eq!(migrated.as_deref(), Some(b"seeded-secret".as_slice()));

        // Verify the secret was actually copied forward into the new service namespace.
        store
            .delete_secret("dev.draki.spark.totp", "master")
            .unwrap();
        assert_eq!(
            store
                .get_secret("dev.draki.spark.plugin.totp-vault", "master")
                .unwrap()
                .as_deref(),
            Some(b"seeded-secret".as_slice())
        );

        store
            .set_secret("dev.draki.spark.plugin.ai", "token", b"sk-test", true)
            .unwrap();
        assert_eq!(
            store
                .get_secret("dev.draki.spark.plugin.ai", "token")
                .unwrap()
                .as_deref(),
            Some(b"sk-test".as_slice())
        );

        store
            .delete_secret("dev.draki.spark.plugin.ai", "token")
            .unwrap();
        assert!(
            store
                .get_secret("dev.draki.spark.plugin.ai", "token")
                .unwrap()
                .is_none()
        );

        // Label validation must still reject empty and control-character inputs under fixture.
        for (service, account) in [("", "account"), ("service", ""), ("bad\nname", "account")] {
            let err = store
                .set_secret(service, account, b"val", false)
                .unwrap_err();
            assert!(
                err.to_string().contains("empty") || err.to_string().contains("control"),
                "{err}"
            );
        }

        // Explicit unsupported backend must remain unsupported even when a fixture is active.
        let unsupported = SecretStore::unsupported();
        assert!(!unsupported.is_biometric_supported());
        assert!(
            unsupported
                .get_secret("dev.draki.spark.plugin.ai", "token")
                .unwrap_err()
                .downcast_ref::<Unsupported>()
                .is_some()
        );
        assert!(
            unsupported
                .set_secret("dev.draki.spark.plugin.ai", "token", b"x", false)
                .unwrap_err()
                .downcast_ref::<Unsupported>()
                .is_some()
        );
        assert!(
            unsupported
                .delete_secret("dev.draki.spark.plugin.ai", "token")
                .unwrap_err()
                .downcast_ref::<Unsupported>()
                .is_some()
        );
    });

    // A fixture with `secrets: None` must not force `is_biometric_supported()` on non-macOS.
    with_test_fixture(BddFixture::default(), || {
        let store = SecretStore::new();
        assert_eq!(store.is_biometric_supported(), cfg!(target_os = "macos"));
    });
}
