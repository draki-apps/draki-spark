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
