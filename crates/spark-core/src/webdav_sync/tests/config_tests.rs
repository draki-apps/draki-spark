use super::super::*;
use super::mock::{PASSWORD, USERNAME};

#[test]
fn allowlist_rejects_secrets_and_traversal_with_distinct_error_reasons() {
    assert_eq!(
        SYNCABLE_CONFIG_FILES,
        [
            "plugins_state.json",
            "hotkey.json",
            "plugin_hotkeys.json",
            "browser_sources.json",
            "snippets.json",
            "quicklinks.json",
            "web_search.json",
            "preferences.json",
            "totp_vault.enc.json",
        ]
    );
    assert!(!SYNCABLE_CONFIG_FILES.contains(&WEBDAV_CONFIG_FILE));
    assert!(!SYNCABLE_CONFIG_FILES.contains(&WEBDAV_STATE_FILE));
    for name in SYNCABLE_CONFIG_FILES {
        validate_syncable_filename(name).unwrap();
        assert!(is_syncable_config_file(name));
    }

    for disallowed in ["webdav.json", "webdav_state.json", "secrets.json"] {
        let err = validate_syncable_filename(disallowed)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("not an allowlisted"),
            "{disallowed} should fail allowlist check, got: {err}"
        );
        assert!(!is_syncable_config_file(disallowed));
    }

    for unsafe_name in [
        "../evil.json",
        "..\\evil.json",
        "hotkey.json/../../evil.json",
        "foo/bar.json",
        r"foo\bar.json",
        ".",
        "..",
        "",
        "hotkey.json\0",
    ] {
        let err = validate_syncable_filename(unsafe_name)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("rejected unsafe"),
            "{unsafe_name:?} should fail safety check, got: {err}"
        );
        assert!(!is_syncable_config_file(unsafe_name));
    }
}

#[test]
fn load_defaults_notes_and_auto_sync_and_clamps_interval_without_rewriting_corrupt_files() {
    let dir = tempfile::tempdir().unwrap();
    let loaded = WebDavConfig::load_or_default(dir.path());
    assert_eq!(loaded, WebDavConfig::default());
    assert_eq!(loaded.remote_path, DEFAULT_REMOTE_PATH);
    assert!(loaded.auto_sync);
    assert!(loaded.sync_notes);
    assert_eq!(loaded.sync_interval_secs, DEFAULT_SYNC_INTERVAL_SECS);
    assert!(!dir.path().join(WEBDAV_CONFIG_FILE).exists());

    let partial = dir.path().join(WEBDAV_CONFIG_FILE);
    std::fs::write(
        &partial,
        "{\"enabled\":true,\"username\":\"ada\",\"sync_interval_secs\":12}\n",
    )
    .unwrap();
    let loaded = WebDavConfig::load_or_default(dir.path());
    assert!(loaded.enabled);
    assert_eq!(loaded.username, "ada");
    assert_eq!(loaded.password, "");
    assert_eq!(loaded.remote_path, DEFAULT_REMOTE_PATH);
    assert!(loaded.auto_sync);
    assert!(loaded.sync_notes);
    assert_eq!(loaded.sync_interval_secs, MIN_SYNC_INTERVAL_SECS);

    std::fs::write(
        &partial,
        "{\"enabled\":true,\"auto_sync\":false,\"sync_notes\":false,\"sync_interval_secs\":99999}\n",
    )
    .unwrap();
    let explicit = WebDavConfig::load_or_default(dir.path());
    assert!(!explicit.auto_sync);
    assert!(!explicit.sync_notes);
    assert_eq!(explicit.sync_interval_secs, MAX_SYNC_INTERVAL_SECS);

    std::fs::write(&partial, "{not-json").unwrap();
    let loaded = WebDavConfig::load_or_default(dir.path());
    assert_eq!(loaded, WebDavConfig::default());
    assert_eq!(std::fs::read_to_string(&partial).unwrap(), "{not-json");
    assert!(!dir.path().join("webdav.json.tmp").exists());
}

#[test]
fn save_round_trips_clamps_interval_clears_state_and_redacts_password() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = sample_config("https://dav.jianguoyun.com/dav/", "spark/spark-config.json");
    let secrets = MemoryWebDavSecretStore::new();
    config.save_with_secrets(dir.path(), &secrets).unwrap();
    let loaded = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(loaded, config);
    let on_disk = std::fs::read_to_string(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap();
    assert!(!on_disk.contains(PASSWORD), "{on_disk}");
    assert!(!on_disk.contains("\"password\""), "{on_disk}");
    assert!(on_disk.ends_with('\n'));
    assert!(!dir.path().join("webdav.json.tmp").exists());
    assert_redacted(&format!("{loaded:?}"));
    assert_redacted(&format!("{loaded:#?}"));
    let client = WebDavClient::new(loaded).unwrap();
    assert_redacted(&format!("{client:?}"));
    assert_eq!(client.config().username, USERNAME);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "mode was {mode:o}");
        let loaded_again = WebDavConfig::load_with_secrets(dir.path(), &secrets);
        assert_eq!(loaded_again.password, PASSWORD);
        let mode_after_load = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode_after_load & 0o777, 0o600);
    }

    let mut unclamped = sample_config("https://dav.jianguoyun.com/dav/", "spark/spark-config.json");
    unclamped.sync_interval_secs = 5;
    unclamped.save_with_secrets(dir.path(), &secrets).unwrap();
    assert_eq!(unclamped.sync_interval_secs, MIN_SYNC_INTERVAL_SECS);
    assert_eq!(
        WebDavConfig::load_or_default(dir.path()).sync_interval_secs,
        MIN_SYNC_INTERVAL_SECS
    );

    WebDavSyncState {
        last_etag: Some("\"stale-etag\"".to_string()),
        last_sync_ms: Some(123),
        last_conflict_count: 1,
        synced_notes: Default::default(),
    }
    .save(dir.path())
    .unwrap();
    assert!(dir.path().join(WEBDAV_STATE_FILE).is_file());
    WebDavConfig::clear_with_secrets(dir.path(), &secrets).unwrap();
    assert!(!dir.path().join(WEBDAV_CONFIG_FILE).exists());
    assert!(!dir.path().join(WEBDAV_STATE_FILE).exists());
    assert_eq!(secrets.peek(), None);
}

#[test]
fn client_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<WebDavClient>();
    assert_send_sync::<WebDavConfig>();
    assert_send_sync::<ConfigSnapshot>();
    assert_send_sync::<AutoSyncCoordinator>();
}

#[test]
fn urls_are_normalized_and_dot_segments_are_rejected() {
    assert_eq!(
        normalize_server_url("https://dav.jianguoyun.com/dav").unwrap(),
        "https://dav.jianguoyun.com/dav/"
    );
    assert_eq!(
        normalize_server_url("https://dav.jianguoyun.com/dav/").unwrap(),
        "https://dav.jianguoyun.com/dav/"
    );
    assert!(normalize_server_url("http://192.168.1.2:5244/dav").is_err());
    assert_eq!(
        normalize_server_url_with_policy("http://192.168.1.2:5244/dav", true).unwrap(),
        "http://192.168.1.2:5244/dav/"
    );
    assert_eq!(
        remote_file_url("https://dav.jianguoyun.com/dav", "spark/spark-config.json")
            .unwrap()
            .as_str(),
        "https://dav.jianguoyun.com/dav/spark/spark-config.json"
    );
    assert_eq!(
        remote_file_url("https://dav.jianguoyun.com/dav/", "/apps/spark/config.json")
            .unwrap()
            .as_str(),
        "https://dav.jianguoyun.com/dav/apps/spark/config.json"
    );

    let file_url = normalize_server_url("file:///tmp/dav")
        .unwrap_err()
        .to_string();
    assert!(
        file_url.contains("http://") || file_url.contains("https://"),
        "{file_url}"
    );
    assert!(normalize_server_url("ftp://example.com/dav").is_err());
    assert!(normalize_server_url("https://example.com/dav/../admin/").is_err());
    assert!(normalize_server_url("https://example.com/dav?token=1").is_err());
    assert!(normalize_server_url(r"https://example.com/dav\x").is_err());
    let userinfo = normalize_server_url(&format!("https://user:{PASSWORD}@example.com/dav"))
        .unwrap_err()
        .to_string();
    assert!(!userinfo.contains(PASSWORD), "{userinfo}");
    assert!(remote_file_url("https://dav.example.com/dav/", "spark/../../etc/passwd").is_err());
    assert!(remote_file_url("https://dav.example.com/dav/", r"spark\config.json").is_err());
    assert!(remote_file_url("https://dav.example.com/dav/", "spark//config.json").is_err());
}

fn assert_redacted(rendered: &str) {
    assert!(rendered.contains("[REDACTED]"), "{rendered}");
    assert!(!rendered.contains(PASSWORD), "{rendered}");
}

fn sample_config(server_url: &str, remote_path: &str) -> WebDavConfig {
    WebDavConfig {
        enabled: true,
        server_url: server_url.to_string(),
        username: USERNAME.to_string(),
        password: PASSWORD.to_string(),
        remote_path: remote_path.to_string(),
        auto_sync: true,
        sync_notes: true,
        sync_interval_secs: DEFAULT_SYNC_INTERVAL_SECS,
        allow_insecure_http: false,
        last_sync_ms: Some(42),
        last_sync_status: Some("ok".to_string()),
        last_etag: Some("\"abc\"".to_string()),
    }
}
