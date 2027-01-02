use spark_core::webdav_sync::MemoryWebDavSecretStore;

use super::super::catalog::{
    GITHUB_SECRET_ACCOUNT, GITHUB_SECRET_SERVICE, clear_github_token_with, has_github_token_with,
    save_github_token_with,
};
use super::webdav::{clear_webdav_config_with, load_webdav_config_with, save_webdav_config_with};
use super::{HostSecretBackend, InMemoryHostSecretBackend, WebDavDraft};

#[test]
fn webdav_host_migrates_legacy_json_enforces_https_never_echoes_and_clears() {
    let dir = super::super::tests_support::TestTemp::new("spark-webdav-secrets");
    let secrets = MemoryWebDavSecretStore::new();
    let webdav_path = dir.path().join("webdav.json");
    let legacy = serde_json::json!({
        "enabled": true,
        "server_url": "https://dav.example.com/dav/",
        "username": "alice",
        "password": "legacy-host-password",
        "remote_path": "spark/spark-config.json",
        "auto_sync": true
    });
    std::fs::write(&webdav_path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();

    // Loading migrates the legacy password to SecretStore, scrubs webdav.json, and never echoes.
    let loaded = load_webdav_config_with(dir.path(), &secrets);
    assert_eq!(loaded.password, "");
    assert!(loaded.password_saved);
    assert_eq!(secrets.peek().as_deref(), Some("legacy-host-password"));
    let scrubbed = std::fs::read_to_string(&webdav_path).unwrap();
    assert!(!scrubbed.contains("legacy-host-password"));
    assert!(!scrubbed.contains("\"password\""));

    // Rejects http:// on private LAN when allow_insecure_http is false.
    let lan_http = format!("http://{}/dav/", "192.168.1.25:5244");
    let err = save_webdav_config_with(
        dir.path(),
        &WebDavDraft {
            server_url: lan_http.clone(),
            username: "alice".into(),
            password: String::new(),
            remote_path: "spark/spark-config.json".into(),
            auto_sync: false,
            allow_insecure_http: false,
        },
        &secrets,
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("allow_insecure_http"), "{err}");

    // Rejects public http:// even when allow_insecure_http is true.
    let public_http = format!("http://{}/dav/", "dav.example.com");
    assert!(
        save_webdav_config_with(
            dir.path(),
            &WebDavDraft {
                server_url: public_http,
                username: "alice".into(),
                password: String::new(),
                remote_path: "spark/spark-config.json".into(),
                auto_sync: false,
                allow_insecure_http: true,
            },
            &secrets,
        )
        .is_err()
    );

    // Allows private LAN http:// when allow_insecure_http is explicitly enabled, keeping secret.
    let saved_lan = save_webdav_config_with(
        dir.path(),
        &WebDavDraft {
            server_url: lan_http.clone(),
            username: "alice".into(),
            password: String::new(),
            remote_path: "spark/spark-config.json".into(),
            auto_sync: true,
            allow_insecure_http: true,
        },
        &secrets,
    )
    .unwrap();
    assert_eq!(saved_lan.password, "");
    assert!(saved_lan.password_saved);
    assert!(saved_lan.allow_insecure_http);
    assert_eq!(secrets.peek().as_deref(), Some("legacy-host-password"));

    // Clear / Disconnect removes secret from SecretStore and deletes webdav.json.
    let cleared = clear_webdav_config_with(dir.path(), &secrets).unwrap();
    assert_eq!(cleared.password, "");
    assert!(!cleared.password_saved);
    assert!(cleared.server_url.is_empty());
    assert!(!cleared.allow_insecure_http);
    assert_eq!(secrets.peek(), None);
    assert!(!webdav_path.exists());
}

#[test]
fn github_token_migrates_legacy_kv_scrubs_plaintext_and_supports_clear() {
    assert_eq!(GITHUB_SECRET_SERVICE, "dev.draki.spark.plugin.github");
    assert_eq!(GITHUB_SECRET_ACCOUNT, "github_token");

    let dir = super::super::tests_support::TestTemp::new("spark-github-secrets");
    let data_dir = dir.path();
    let marker = data_dir.join("github-token.present");
    let kv_dir = data_dir.join("plugin-data").join("github");
    std::fs::create_dir_all(&kv_dir).unwrap();
    let kv_path = kv_dir.join("kv.json");
    std::fs::write(
        &kv_path,
        br#"{"github_token":"ghp_legacy_plaintext","token":"ghp_legacy_plaintext","keep_pref":"1"}"#,
    )
    .unwrap();

    let secrets = InMemoryHostSecretBackend::new();

    // First check migrates legacy kv.json PAT into SecretStore and scrubs token keys on disk.
    assert!(has_github_token_with(
        data_dir,
        &marker,
        "github",
        GITHUB_SECRET_SERVICE,
        &secrets
    ));
    assert!(marker.is_file());
    assert_eq!(
        secrets
            .get_secret(GITHUB_SECRET_SERVICE, GITHUB_SECRET_ACCOUNT)
            .unwrap()
            .as_deref(),
        Some("ghp_legacy_plaintext")
    );
    let remaining_kv = std::fs::read_to_string(&kv_path).unwrap();
    assert!(!remaining_kv.contains("ghp_legacy_plaintext"));
    assert!(!remaining_kv.contains("github_token"));
    assert!(remaining_kv.contains("keep_pref"));

    // Saving a new PAT updates SecretStore without writing to kv.json.
    save_github_token_with(
        "  ghp_fresh_keychain_pat  ",
        data_dir,
        &marker,
        "github",
        GITHUB_SECRET_SERVICE,
        &secrets,
    )
    .unwrap();
    assert_eq!(
        secrets
            .get_secret(GITHUB_SECRET_SERVICE, GITHUB_SECRET_ACCOUNT)
            .unwrap()
            .as_deref(),
        Some("ghp_fresh_keychain_pat")
    );
    assert!(
        !std::fs::read_to_string(&kv_path)
            .unwrap()
            .contains("ghp_fresh_keychain_pat")
    );

    // Clear Token removes secret and marker file.
    clear_github_token_with(data_dir, &marker, "github", GITHUB_SECRET_SERVICE, &secrets).unwrap();
    assert!(!marker.exists());
    assert!(
        !secrets
            .has_secret(GITHUB_SECRET_SERVICE, GITHUB_SECRET_ACCOUNT)
            .unwrap()
    );
    assert!(!has_github_token_with(
        data_dir,
        &marker,
        "github",
        GITHUB_SECRET_SERVICE,
        &secrets
    ));
}
