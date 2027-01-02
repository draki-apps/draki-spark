use super::super::http::enforce_transport_security;
use super::super::*;
use super::mock::{MockReply, MockServer, PASSWORD, USERNAME};

struct FailingSecretStore;

impl WebDavSecretStore for FailingSecretStore {
    fn get_password(&self) -> anyhow::Result<Option<String>> {
        anyhow::bail!("simulated secret store unavailable")
    }
    fn set_password(&self, _password: &str) -> anyhow::Result<()> {
        anyhow::bail!("simulated secret store write locked")
    }
    fn delete_password(&self) -> anyhow::Result<()> {
        anyhow::bail!("simulated secret store delete locked")
    }
}

#[test]
fn legacy_plaintext_password_migrates_once_to_secret_store_and_scrubs_disk() {
    assert_eq!(WEBDAV_SECRET_SERVICE, "dev.draki.spark.core");
    assert_eq!(WEBDAV_SECRET_ACCOUNT, "webdav_password");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(WEBDAV_CONFIG_FILE);
    let legacy = serde_json::json!({
        "enabled": true,
        "server_url": "https://dav.example.com/dav/",
        "username": "alice",
        "password": "legacy-plaintext-secret",
        "remote_path": "spark/spark-config.json",
        "auto_sync": true
    });
    std::fs::write(&path, serde_json::to_vec_pretty(&legacy).unwrap()).unwrap();

    // If the secret store refuses writes, migration keeps the on-disk file intact (no data loss).
    let unmigrated = WebDavConfig::load_with_secrets(dir.path(), &FailingSecretStore);
    assert_eq!(unmigrated.password, "legacy-plaintext-secret");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("legacy-plaintext-secret")
    );

    // Healthy in-memory secret store migrates the password and scrubs `"password"` from disk.
    let secrets = MemoryWebDavSecretStore::new();
    let migrated = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(migrated.password, "legacy-plaintext-secret");
    assert_eq!(secrets.peek().as_deref(), Some("legacy-plaintext-secret"));

    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(!on_disk.contains("legacy-plaintext-secret"), "{on_disk}");
    assert!(!on_disk.contains("\"password\""), "{on_disk}");

    // Subsequent loads read the password purely from the secret store.
    let second = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(second.password, "legacy-plaintext-secret");
    assert_eq!(second.username, "alice");
    assert!(second.auto_sync);

    // Saving with an empty draft password preserves the existing secret in Keychain.
    let mut update_meta = second.clone();
    update_meta.password.clear();
    update_meta.remote_path = "team/spark.json".to_string();
    update_meta.save_with_secrets(dir.path(), &secrets).unwrap();
    assert_eq!(secrets.peek().as_deref(), Some("legacy-plaintext-secret"));
    assert_eq!(update_meta.password, "legacy-plaintext-secret");

    // Clear / Disconnect removes the secret and deletes webdav.json.
    let cleared = WebDavConfig::clear_with_secrets(dir.path(), &secrets).unwrap();
    assert_eq!(cleared, WebDavConfig::default());
    assert_eq!(secrets.peek(), None);
    assert!(!path.exists());
}

#[test]
fn empty_legacy_password_field_is_scrubbed_while_keeping_existing_secret() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(WEBDAV_CONFIG_FILE);
    let legacy = serde_json::json!({
        "enabled": true,
        "server_url": "https://dav.example.com/dav/",
        "username": "ada",
        "password": ""
    });
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let secrets = MemoryWebDavSecretStore::with_password("already-in-keychain");
    let loaded = WebDavConfig::load_with_secrets(dir.path(), &secrets);
    assert_eq!(loaded.password, "already-in-keychain");
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(!on_disk.contains("\"password\""), "{on_disk}");
}

fn http_url(host: &str, path: &str) -> String {
    format!("http://{host}{path}")
}

#[test]
fn https_is_enforced_by_default_and_insecure_http_requires_private_host_plus_opt_in() {
    // Public / non-RFC1918 HTTP hosts are ALWAYS rejected, even when allow_insecure_http is true.
    for host in [
        "dav.example.com",
        "198.51.100.1",
        "203.0.113.10:8080",
        "172.15.255.255",
        "172.32.0.1",
        "100.64.0.1",
        "[2001:db8::1]",
    ] {
        let candidate = http_url(host, "/dav");
        assert!(
            normalize_server_url(&candidate).is_err(),
            "expected default rejection for {candidate}"
        );
        let err = normalize_server_url_with_policy(&candidate, true)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("https://") && err.contains("localhost or RFC1918"),
            "{candidate}: {err}"
        );
        assert!(enforce_transport_security(&candidate, true).is_err());
    }

    // Loopback and RFC1918 private LAN HTTP hosts are rejected by default, allowed with opt-in.
    for (host, normalized_host) in [
        ("localhost:5244", "localhost:5244"),
        ("LOCALHOST", "localhost"),
        ("127.0.0.1:8080", "127.0.0.1:8080"),
        ("[::1]:8080", "[::1]:8080"),
        ("10.0.0.12:5244", "10.0.0.12:5244"),
        ("172.16.0.1", "172.16.0.1"),
        ("172.31.255.254", "172.31.255.254"),
        ("192.168.1.2:5244", "192.168.1.2:5244"),
    ] {
        let candidate = http_url(host, "/dav");
        let expected = http_url(normalized_host, "/dav/");
        let default_err = normalize_server_url(&candidate).unwrap_err().to_string();
        assert!(
            default_err.contains("allow_insecure_http"),
            "{candidate}: {default_err}"
        );
        assert!(remote_file_url(&candidate, "spark/config.json").is_err());
        assert!(enforce_transport_security(&candidate, false).is_err());

        assert_eq!(
            normalize_server_url_with_policy(&candidate, true).unwrap(),
            expected
        );
        assert!(enforce_transport_security(&expected, true).is_ok());
    }
}

#[test]
fn client_blocks_loopback_http_without_opt_in_before_sending_basic_auth() {
    let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
    let config = WebDavConfig {
        enabled: true,
        server_url: http_url(&format!("127.0.0.1:{}", server.addr.port()), "/dav/"),
        username: USERNAME.to_string(),
        password: PASSWORD.to_string(),
        allow_insecure_http: false,
        ..WebDavConfig::default()
    };
    let client = WebDavClient::new(config).unwrap();
    let err = client.test_connection().unwrap_err().to_string();
    assert!(err.contains("allow_insecure_http"), "{err}");
    assert!(!err.contains(PASSWORD), "{err}");
    assert!(
        server.requests().is_empty(),
        "must never transmit credentials over HTTP when allow_insecure_http is false"
    );
}
