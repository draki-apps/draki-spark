use std::collections::BTreeMap;

use super::super::*;
use super::mock::snapshot_with;

#[test]
fn collect_skips_missing_files_and_rejects_invalid_json() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
    std::fs::write(
        dir.path().join(WEBDAV_CONFIG_FILE),
        r#"{"password":"UNIQUE-SECRET-MARKER"}"#,
    )
    .unwrap();
    std::fs::write(dir.path().join("secrets.json"), r#"{"token":"nope"}"#).unwrap();
    std::fs::write(dir.path().join("clipboard.sqlite"), b"sqlite").unwrap();
    std::fs::write(dir.path().join("shot.png"), b"png").unwrap();

    let snapshot = collect_local_snapshot(dir.path()).unwrap();
    assert_eq!(snapshot.schema_version, SCHEMA_VERSION);
    assert!(snapshot.updated_at_ms > 1_700_000_000_000);
    assert!(!snapshot.device_name.is_empty());
    assert!(!snapshot.device_name.contains('\n'));
    assert_eq!(
        snapshot.files.keys().cloned().collect::<Vec<_>>(),
        vec!["hotkey.json".to_string()]
    );
    let encoded = serde_json::to_string(&snapshot).unwrap();
    assert!(!encoded.contains("UNIQUE-SECRET-MARKER"));
    assert!(!encoded.contains("webdav.json"));
    assert!(!encoded.contains("secrets.json"));

    std::fs::write(dir.path().join("preferences.json"), "{").unwrap();
    let err = collect_local_snapshot(dir.path()).unwrap_err().to_string();
    assert!(err.contains("preferences.json"), "{err}");
    assert!(err.contains("not valid JSON"), "{err}");

    let missing = dir.path().join("missing-config");
    let err = collect_local_snapshot(&missing).unwrap_err().to_string();
    assert!(err.contains("does not exist"), "{err}");

    #[cfg(unix)]
    {
        std::fs::remove_file(dir.path().join("preferences.json")).unwrap();
        std::os::unix::fs::symlink("hotkey.json", dir.path().join("snippets.json")).unwrap();
        let err = collect_local_snapshot(dir.path()).unwrap_err().to_string();
        assert!(err.contains("symlink"), "{err}");
    }
}

#[test]
fn apply_rejects_bad_snapshots_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
    std::fs::write(dir.path().join(WEBDAV_CONFIG_FILE), "keep-me").unwrap();

    let mut bad_version = snapshot_with(BTreeMap::from([(
        "hotkey.json".to_string(),
        serde_json::json!({"active_hotkey": "Alt+Space"}),
    )]));
    bad_version.schema_version = 99;
    let err = apply_snapshot_to_local(dir.path(), &bad_version)
        .unwrap_err()
        .to_string();
    assert!(err.contains("schema_version"), "{err}");
    assert!(err.contains("99"), "{err}");
    assert!(err.contains('1'), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
        "{\"old\":true}\n"
    );
    assert!(!dir.path().join(".webdav-backup").exists());

    let mut traversal = BTreeMap::new();
    traversal.insert(
        format!("../spark-evil-{}.json", std::process::id()),
        serde_json::json!({"pwned": true}),
    );
    let marker = traversal.keys().next().unwrap().clone();
    let err = apply_snapshot_to_local(dir.path(), &snapshot_with(traversal))
        .unwrap_err()
        .to_string();
    assert!(err.contains("rejected unsafe"), "{err}");
    let outside_name = marker.trim_start_matches("../");
    assert!(!dir.path().parent().unwrap().join(outside_name).exists());
    assert!(!dir.path().join(".webdav-backup").exists());

    let mut secrets = BTreeMap::new();
    secrets.insert(
        "webdav.json".to_string(),
        serde_json::json!({"password": "nope"}),
    );
    secrets.insert("hotkey.json".to_string(), serde_json::json!({"ok": true}));
    let err = apply_snapshot_to_local(dir.path(), &snapshot_with(secrets))
        .unwrap_err()
        .to_string();
    assert!(err.contains("webdav.json"), "{err}");
    assert!(err.contains("not an allowlisted"), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
        "{\"old\":true}\n"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap(),
        "keep-me"
    );
}

#[cfg(unix)]
#[test]
fn apply_snapshot_restores_totp_vault_as_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let files = BTreeMap::from([(
        "totp_vault.enc.json".to_string(),
        serde_json::json!({"vault": "secret"}),
    )]);
    let names = apply_snapshot_to_local(dir.path(), &snapshot_with(files)).unwrap();
    assert_eq!(names, vec!["totp_vault.enc.json".to_string()]);
    let path = dir.path().join("totp_vault.enc.json");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("secret"), "{text}");
    assert!(!dir.path().join("totp_vault.enc.json.tmp").exists());
}
