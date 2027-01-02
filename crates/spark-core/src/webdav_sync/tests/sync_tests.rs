use std::sync::Arc;

use super::super::*;
use super::mock::*;

#[test]
fn push_creates_directories_and_puts_allowlisted_bundle() {
    let mkcol_count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&mkcol_count);
    let server = MockServer::spawn(move |request| match request.method.as_str() {
        "MKCOL" => {
            let seen = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if seen == 0 {
                MockReply::status(301, "Moved Permanently")
            } else {
                MockReply::status(405, "Method Not Allowed")
            }
        }
        "PUT" => MockReply::status(201, "Created").with_header("ETag", "\"push-etag\""),
        _ => MockReply::status(500, "Internal Server Error"),
    });
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    std::fs::write(
        dir.path().join("preferences.json"),
        "{\"theme\":\"light\"}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("hotkey.json"),
        "{\"active_hotkey\":\"Alt+Space\"}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("snippets.json"), "{\"items\":[]}\n").unwrap();
    std::fs::write(dir.path().join("clipboard.sqlite"), b"sqlite").unwrap();
    let mut config = config_for(&server, "team/spark/spark-config.json");
    config.last_etag = Some("previous-etag".to_string());
    config.save_with_secrets(dir.path(), &secrets).unwrap();
    std::fs::write(
        dir.path().join("secrets.json"),
        r#"{"token":"UNIQUE-SECRET-MARKER"}"#,
    )
    .unwrap();

    let outcome = push_and_record_with_secrets(dir.path(), &secrets).unwrap();
    assert_eq!(outcome.file_count, 3);
    assert_eq!(outcome.files.len(), 3);
    assert_eq!(
        outcome.files,
        vec![
            "hotkey.json".to_string(),
            "preferences.json".to_string(),
            "snippets.json".to_string()
        ]
    );
    assert_eq!(outcome.etag.as_deref(), Some("\"push-etag\""));
    assert!(outcome.message.contains("Pushed"));
    assert!(outcome.message.contains("3 config files"));
    assert_eq!(
        methods(&server),
        vec!["MKCOL".to_string(), "MKCOL".to_string(), "PUT".to_string()]
    );
    let requests = server.requests();
    assert_eq!(requests[0].path, "/dav/team");
    assert_eq!(requests[1].path, "/dav/team/spark");
    assert_eq!(requests[2].path, "/dav/team/spark/spark-config.json");
    assert_eq!(
        header_value(&requests[2], "authorization").as_deref(),
        Some(basic_authorization(USERNAME, PASSWORD).as_str())
    );
    let content_type = header_value(&requests[2], "content-type").unwrap();
    assert!(content_type.contains("application/json"), "{content_type}");
    let body = String::from_utf8(requests[2].body.clone()).unwrap();
    assert!(body.ends_with('\n'));
    let bundle: ConfigSnapshot = serde_json::from_str(&body).unwrap();
    assert_eq!(bundle.schema_version, 1);
    assert!(bundle.files.contains_key("hotkey.json"));
    assert!(bundle.files.contains_key("preferences.json"));
    assert!(bundle.files.contains_key("snippets.json"));
    assert!(!bundle.files.contains_key("webdav.json"));
    assert!(!body.contains("webdav.json"), "{body}");
    assert!(!body.contains(PASSWORD), "{body}");
    assert!(!body.contains("UNIQUE-SECRET-MARKER"), "{body}");
    assert!(!body.contains("clipboard.sqlite"), "{body}");
    let hotkey_at = body.find("\"hotkey.json\"").unwrap();
    let preferences_at = body.find("\"preferences.json\"").unwrap();
    assert!(hotkey_at < preferences_at);

    let on_disk = std::fs::read_to_string(dir.path().join(WEBDAV_CONFIG_FILE)).unwrap();
    assert!(!on_disk.contains(PASSWORD), "{on_disk}");
    assert!(!on_disk.contains("\"password\""), "{on_disk}");
    let saved = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(saved.password, PASSWORD);
    assert_eq!(saved.last_etag.as_deref(), Some("\"push-etag\""));
    assert!(saved.last_sync_status.unwrap().contains("Pushed"));
    assert!(saved.last_sync_ms.unwrap() > 1_700_000_000_000);
}

#[test]
fn push_of_a_root_file_does_not_mkcol() {
    let server = MockServer::spawn(|request| match request.method.as_str() {
        "PUT" => MockReply::status(204, "No Content"),
        _ => MockReply::status(500, "Internal Server Error"),
    });
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
    let client = WebDavClient::new(config_for(&server, "spark-config.json")).unwrap();
    let outcome = client.push_config(dir.path()).unwrap();
    assert_eq!(outcome.files, vec!["hotkey.json".to_string()]);
    assert_eq!(methods(&server), vec!["PUT".to_string()]);
    assert_eq!(server.requests()[0].path, "/dav/spark-config.json");
}

#[test]
fn failed_push_records_status_without_replacing_etag() {
    let server = MockServer::spawn(|_| MockReply::status(401, "Unauthorized"));
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();
    let mut config = config_for(&server, "team/spark/spark-config.json");
    config.last_etag = Some("previous-etag".to_string());
    config.save_with_secrets(dir.path(), &secrets).unwrap();
    let err = push_and_record_with_secrets(dir.path(), &secrets)
        .unwrap_err()
        .to_string();
    assert!(err.contains("Authentication failed"), "{err}");
    let saved = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(saved.password, PASSWORD);
    assert_eq!(saved.last_etag.as_deref(), Some("previous-etag"));
    let status = saved.last_sync_status.unwrap();
    assert!(status.starts_with("error:"), "{status}");
    assert!(status.contains("Authentication failed"), "{status}");
    assert!(saved.last_sync_ms.is_some());
    assert_eq!(methods(&server), vec!["MKCOL".to_string()]);
}

#[test]
fn pull_restores_files_and_keeps_a_backup() {
    let snapshot = serde_json::json!({
        "schema_version": 1,
        "updated_at_ms": 1_700_000_000_123_i64,
        "device_name": "other-mac",
        "files": {
            "preferences.json": {"theme": "dark"},
            "hotkey.json": {"active_hotkey": "Alt+Space"}
        }
    });
    let body = serde_json::to_vec(&snapshot).unwrap();
    let server = MockServer::spawn(move |request| {
        assert_eq!(request.method, "GET");
        MockReply::status(200, "OK")
            .with_header("ETag", "\"pull-etag\"")
            .with_body(body.clone())
    });
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    std::fs::write(
        dir.path().join("hotkey.json"),
        "{\"active_hotkey\":\"Cmd+Space\"}\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("preferences.json"),
        "{\"theme\":\"light\"}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("snippets.json"), "{\"kept\":true}\n").unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(dir.path(), &secrets)
        .unwrap();

    let outcome = pull_and_record_with_secrets(dir.path(), &secrets).unwrap();
    assert_eq!(
        outcome.files,
        vec!["hotkey.json".to_string(), "preferences.json".to_string()]
    );
    assert_eq!(outcome.file_count, 2);
    assert_eq!(outcome.updated_at_ms, 1_700_000_000_123);
    assert_eq!(outcome.etag.as_deref(), Some("\"pull-etag\""));
    assert!(outcome.message.contains("Pulled"));
    assert_eq!(server.requests()[0].path, "/dav/spark/spark-config.json");

    let hotkey = std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap();
    assert!(hotkey.ends_with('\n'));
    assert!(!hotkey.ends_with("\n\n"));
    assert!(hotkey.contains('\n'));
    let hotkey_value: serde_json::Value = serde_json::from_str(&hotkey).unwrap();
    assert_eq!(hotkey_value["active_hotkey"], "Alt+Space");
    let preferences = std::fs::read_to_string(dir.path().join("preferences.json")).unwrap();
    assert!(preferences.ends_with('\n'));
    let preferences_value: serde_json::Value = serde_json::from_str(&preferences).unwrap();
    assert_eq!(preferences_value["theme"], "dark");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("snippets.json")).unwrap(),
        "{\"kept\":true}\n"
    );
    assert!(!dir.path().join("hotkey.json.tmp").exists());
    assert!(!dir.path().join("preferences.json.tmp").exists());

    let backup = dir.path().join(".webdav-backup");
    assert_eq!(
        std::fs::read_to_string(backup.join("hotkey.json")).unwrap(),
        "{\"active_hotkey\":\"Cmd+Space\"}\n"
    );
    assert_eq!(
        std::fs::read_to_string(backup.join("preferences.json")).unwrap(),
        "{\"theme\":\"light\"}\n"
    );
    assert_eq!(
        std::fs::read_to_string(backup.join("snippets.json")).unwrap(),
        "{\"kept\":true}\n"
    );
    assert!(!backup.join(WEBDAV_CONFIG_FILE).exists());

    let saved = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(saved.password, PASSWORD);
    assert_eq!(saved.last_etag.as_deref(), Some("\"pull-etag\""));
    assert!(saved.last_sync_status.unwrap().contains("Pulled"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join(WEBDAV_CONFIG_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn pull_404_has_a_clear_message_and_records_it() {
    let server = MockServer::spawn(|_| MockReply::status(404, "Not Found"));
    let dir = tempfile::tempdir().unwrap();
    let secrets = MemoryWebDavSecretStore::new();
    std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
    config_for(&server, "spark/spark-config.json")
        .save_with_secrets(dir.path(), &secrets)
        .unwrap();
    let err = pull_and_record_with_secrets(dir.path(), &secrets)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("No remote config found yet; push first"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
        "{\"old\":true}\n"
    );
    assert!(!dir.path().join(".webdav-backup").exists());
    let saved = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert!(
        saved
            .last_sync_status
            .unwrap()
            .contains("No remote config found yet; push first")
    );
}

#[test]
fn pull_rejects_an_unsupported_schema_without_touching_local_files() {
    let body = serde_json::to_vec(&serde_json::json!({
        "schema_version": 99,
        "updated_at_ms": 5,
        "device_name": "other",
        "files": {"hotkey.json": {"active_hotkey": "Alt+Space"}}
    }))
    .unwrap();
    let server = MockServer::spawn(move |_| MockReply::status(200, "OK").with_body(body.clone()));
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{\"old\":true}\n").unwrap();
    let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
    let err = client.pull_config(dir.path()).unwrap_err().to_string();
    assert!(err.contains("schema_version"), "{err}");
    assert!(err.contains("99"), "{err}");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("hotkey.json")).unwrap(),
        "{\"old\":true}\n"
    );
    assert!(!dir.path().join(".webdav-backup").exists());
}

#[test]
fn unsafe_urls_and_remote_paths_never_hit_the_network() {
    let server = MockServer::spawn(|_| MockReply::status(500, "should not be called"));
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("hotkey.json"), "{}\n").unwrap();

    let mut file_config = config_for(&server, "spark/spark-config.json");
    file_config.server_url = "file:///tmp/dav".to_string();
    let client = WebDavClient::new(file_config).unwrap();
    let err = client.push_config(dir.path()).unwrap_err().to_string();
    assert!(err.contains("http://") || err.contains("https://"), "{err}");

    let client = WebDavClient::new(config_for(&server, "../secret.json")).unwrap();
    let err = client.pull_config(dir.path()).unwrap_err().to_string();
    assert!(err.contains("unsafe") || err.contains(".."), "{err}");
    assert!(server.requests().is_empty());
}

#[test]
fn connection_and_tls_failures_are_actionable() {
    let config = WebDavConfig {
        server_url: "http://127.0.0.1:1/dav/".to_string(),
        username: USERNAME.to_string(),
        password: PASSWORD.to_string(),
        allow_insecure_http: true,
        ..WebDavConfig::default()
    };
    let err = WebDavClient::new(config)
        .unwrap()
        .test_connection()
        .unwrap_err()
        .to_string();
    assert!(err.contains("Could not connect"), "{err}");
    assert!(!err.contains(PASSWORD), "{err}");

    let server = MockServer::spawn(|_| MockReply::status(200, "OK"));
    let mut config = config_for(&server, "spark/spark-config.json");
    config.server_url = format!("https://127.0.0.1:{}/dav/", server.addr.port());
    let err = WebDavClient::new(config)
        .unwrap()
        .test_connection()
        .unwrap_err()
        .to_string();
    assert!(err.contains("TLS error"), "{err}");
    assert!(!err.contains(PASSWORD), "{err}");
}

#[test]
fn sync_methods_work_inside_an_existing_runtime() {
    let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
    let config = config_for(&server, "spark/spark-config.json");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async move {
        let client = WebDavClient::new(config).unwrap();
        let report = client.test_connection().unwrap();
        assert_eq!(report.status, 207);
        assert_eq!(report.method, "PROPFIND");
    });
}
