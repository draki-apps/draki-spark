use super::super::http::MAX_SNAPSHOT_BYTES;
use super::super::*;
use super::mock::*;

#[test]
fn oversized_responses_are_rejected_before_they_are_buffered() {
    let length_server = MockServer::spawn(|_| {
        MockReply::status(200, "OK").with_content_length(MAX_SNAPSHOT_BYTES + 1)
    });
    let dir = tempfile::tempdir().unwrap();
    let client = WebDavClient::new(config_for(&length_server, "spark/spark-config.json")).unwrap();
    let err = client.pull_config(dir.path()).unwrap_err().to_string();
    assert!(
        err.contains("larger than") && err.contains(&MAX_SNAPSHOT_BYTES.to_string()),
        "{err}"
    );
    assert!(!dir.path().join(".webdav-backup").exists());

    let chunked_server =
        MockServer::spawn(|_| MockReply::status(200, "OK").chunked(MAX_SNAPSHOT_BYTES + 1));
    let client = WebDavClient::new(config_for(&chunked_server, "spark/spark-config.json")).unwrap();
    let err = client.pull_config(dir.path()).unwrap_err().to_string();
    assert!(
        err.contains("larger than") && err.contains(&MAX_SNAPSHOT_BYTES.to_string()),
        "{err}"
    );
    assert!(err.contains("downloading the config snapshot"), "{err}");
    assert!(!dir.path().join(".webdav-backup").exists());
    assert!(!dir.path().join("hotkey.json").exists());
}

#[test]
fn propfind_multi_status_sends_basic_auth_and_depth() {
    assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
    let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
    let report = client.test_connection().unwrap();
    assert_eq!(report.status, 207);
    assert_eq!(report.method, "PROPFIND");
    assert!(report.message.contains("succeeded"));
    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].method, "PROPFIND");
    assert!(requests[0].path == "/dav" || requests[0].path == "/dav/");
    assert_eq!(header_value(&requests[0], "depth").as_deref(), Some("0"));
    assert_eq!(
        header_value(&requests[0], "authorization").as_deref(),
        Some(basic_authorization(USERNAME, PASSWORD).as_str())
    );
    let body = String::from_utf8_lossy(&requests[0].body);
    assert!(body.contains("propfind"), "{body}");
}

#[test]
fn propfind_unauthorized_does_not_fall_back() {
    let server = MockServer::spawn(|_| MockReply::status(401, "Unauthorized"));
    let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
    let err = client.test_connection().unwrap_err().to_string();
    assert!(err.contains("Authentication failed"), "{err}");
    assert!(!err.contains(PASSWORD), "{err}");
    assert_eq!(methods(&server), vec!["PROPFIND".to_string()]);
}

#[test]
fn propfind_200_and_204_are_success() {
    for status in [200_u16, 204] {
        let server = MockServer::spawn(move |_| MockReply::status(status, "OK"));
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let report = client.test_connection().unwrap();
        assert_eq!(report.status, status);
        assert_eq!(report.method, "PROPFIND");
    }
}

#[test]
fn forbidden_and_missing_url_are_actionable() {
    for (status, needle) in [(403, "Forbidden"), (404, "Remote URL not found")] {
        let server = MockServer::spawn(move |_| MockReply::status(status, "nope"));
        let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
        let err = client.test_connection().unwrap_err().to_string();
        assert!(err.contains(needle), "{err}");
    }
}

#[test]
fn propfind_405_falls_back_to_options() {
    let server = MockServer::spawn(|request| match request.method.as_str() {
        "PROPFIND" => MockReply::status(405, "Method Not Allowed"),
        "OPTIONS" => MockReply::status(200, "OK"),
        _ => MockReply::status(500, "Internal Server Error"),
    });
    let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
    let report = client.test_connection().unwrap();
    assert_eq!(report.method, "OPTIONS");
    assert_eq!(report.status, 200);
    assert_eq!(
        methods(&server),
        vec!["PROPFIND".to_string(), "OPTIONS".to_string()]
    );
}

#[test]
fn propfind_and_options_501_fall_back_to_head() {
    let server = MockServer::spawn(|request| match request.method.as_str() {
        "PROPFIND" | "OPTIONS" => MockReply::status(501, "Not Implemented"),
        "HEAD" => MockReply::status(204, "No Content"),
        _ => MockReply::status(500, "Internal Server Error"),
    });
    let client = WebDavClient::new(config_for(&server, "spark/spark-config.json")).unwrap();
    let report = client.test_connection().unwrap();
    assert_eq!(report.method, "HEAD");
    assert_eq!(report.status, 204);
    assert_eq!(
        methods(&server),
        vec![
            "PROPFIND".to_string(),
            "OPTIONS".to_string(),
            "HEAD".to_string()
        ]
    );
}

#[test]
fn omits_basic_auth_when_credentials_are_empty() {
    let server = MockServer::spawn(|_| MockReply::status(207, "Multi-Status"));
    let mut config = config_for(&server, "spark/spark-config.json");
    config.username.clear();
    config.password.clear();
    let client = WebDavClient::new(config).unwrap();
    client.test_connection().unwrap();
    assert!(header_value(&server.requests()[0], "authorization").is_none());
}
