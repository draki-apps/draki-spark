use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

use draki_plugin_updater::UpdateTransport;
use url::Url;

use super::baseline::BaselineCache;
use super::engine::{SparkUpdater, SparkUpdaterSettings, release_url_allowed};
use super::fs_util::cleanup_orphaned_staging;
use super::tests_part1::{MockServer, TempTree};
use super::transport::{
    DEFAULT_RELEASE_BASE_URL, MAX_REDIRECT_HOPS, ReqwestUpdateTransport, current_manifest_platform,
    validate_redirect_hop,
};

#[test]
fn remote_http_and_unsafe_redirects_are_rejected_even_in_test_mode() {
    let gh_manifest = format!("{DEFAULT_RELEASE_BASE_URL}/manifest.json");
    let loopback_v4 = ["http", "://", "127.0.0.1:8080/manifest.json"].concat();
    let loopback_local = ["http", "://", "localhost:8080/manifest.json"].concat();
    let loopback_v6 = ["http", "://", "[::1]:8080/manifest.json"].concat();
    for allowed in [&loopback_v4, &loopback_local, &loopback_v6, &gh_manifest] {
        let parsed = Url::parse(allowed).expect("valid url");
        assert!(
            release_url_allowed(&parsed, true).is_ok(),
            "expected {allowed} to be allowed in loopback test mode"
        );
    }

    let remote_http = ["http", "://", "example.com/Spark.dmg"].concat();
    let gh_http = gh_manifest.replacen("https://", "http://", 1);
    let ftp_loopback = ["ftp", "://", "127.0.0.1/manifest.json"].concat();
    let file_local = ["file", "://", "/tmp/manifest.json"].concat();
    let untrusted_https = "https://example.com/Spark.dmg".to_owned();
    let cred_loopback = ["http", "://", "user@127.0.0.1:8080/manifest.json"].concat();
    for rejected in [
        &remote_http,
        &gh_http,
        &ftp_loopback,
        &file_local,
        &untrusted_https,
        &cred_loopback,
    ] {
        let parsed = Url::parse(rejected).expect("valid url");
        assert!(
            release_url_allowed(&parsed, true).is_err(),
            "expected {rejected} to be rejected even when allow_insecure_http=true"
        );
    }

    let dir = TempTree::new();
    let remote_http_settings =
        SparkUpdaterSettings::insecure_dry_run(&remote_http, dir.path(), None);
    let err = match SparkUpdater::with_settings(remote_http_settings) {
        Ok(_) => panic!("remote http manifest must be rejected"),
        Err(err) => err,
    };
    assert!(err.to_string().contains("HTTPS is required"), "{err}");

    let https_origin = Url::parse(&gh_manifest).expect("origin");
    let http_downgrade = Url::parse(&loopback_v4).expect("downgrade");
    let downgrade_err =
        validate_redirect_hop(std::slice::from_ref(&https_origin), &http_downgrade, true)
            .expect_err("scheme");
    assert!(
        downgrade_err.contains("downgrade from HTTPS"),
        "{downgrade_err}"
    );

    let untrusted_hop = Url::parse(&untrusted_https).expect("untrusted");
    assert!(
        validate_redirect_hop(std::slice::from_ref(&https_origin), &untrusted_hop, false).is_err()
    );

    let chain: Vec<Url> = (0..MAX_REDIRECT_HOPS)
        .map(|_| https_origin.clone())
        .collect();
    let limit_err = validate_redirect_hop(&chain, &https_origin, false).expect_err("max hops");
    assert!(
        limit_err.contains("too many update redirects"),
        "{limit_err}"
    );
}

fn drain_http_request_headers(stream: &mut std::net::TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut collected = Vec::with_capacity(256);
    let mut buf = [0u8; 512];
    while let Ok(read) = stream.read(&mut buf) {
        if read == 0 {
            break;
        }
        collected.extend_from_slice(&buf[..read]);
        if collected.windows(4).any(|w| w == b"\r\n\r\n") || collected.len() > 8192 {
            break;
        }
    }
}

#[test]
fn transport_enforces_redirect_validation_read_timeout_and_response_bounds() {
    let remote_http_target = ["http", "://", "example.com/Spark.dmg"].concat();
    let redir_listener = TcpListener::bind("127.0.0.1:0").expect("bind redirect server");
    let redir_addr = redir_listener.local_addr().expect("addr");
    let redir_handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = redir_listener.accept() {
            drain_http_request_headers(&mut stream);
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: {remote_http_target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Write);
        }
    });
    let transport = ReqwestUpdateTransport::with_https_only("0.3.1", false).expect("transport");
    let redir_raw = ["http", "://", &redir_addr.to_string(), "/manifest.json"].concat();
    let redir_url = Url::parse(&redir_raw).expect("url");
    let redir_err = transport
        .fetch_manifest(&redir_url)
        .expect_err("redirect to remote HTTP must fail");
    assert!(
        redir_err.to_string().contains("HTTPS is required")
            || redir_err.to_string().contains("redirect"),
        "{redir_err}"
    );
    let _ = redir_handle.join();

    let huge_manifest = vec![b' '; 1024 * 1024 + 64];
    let mut files = HashMap::new();
    files.insert("/huge.json".to_owned(), huge_manifest.clone());
    let server = MockServer::start(files);
    let huge_url = Url::parse(&server.url("/huge.json")).expect("huge url");
    let size_err = transport
        .fetch_manifest(&huge_url)
        .expect_err("oversized manifest must fail");
    assert!(size_err.to_string().contains("exceeds limit"), "{size_err}");

    let stream_cap_listener = TcpListener::bind("127.0.0.1:0").expect("bind stream cap server");
    let stream_cap_addr = stream_cap_listener.local_addr().expect("stream cap addr");
    let stream_cap_handle = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = stream_cap_listener.accept() {
            drain_http_request_headers(&mut stream);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(&huge_manifest);
            let _ = stream.flush();
        }
    });
    let stream_cap_raw = ["http", "://", &stream_cap_addr.to_string(), "/stream.json"].concat();
    let stream_cap_url = Url::parse(&stream_cap_raw).expect("stream cap url");
    let stream_size_err = transport
        .fetch_manifest(&stream_cap_url)
        .expect_err("unbounded streaming manifest must fail");
    let _ = stream_cap_handle.join();
    assert!(
        stream_size_err
            .to_string()
            .contains("response exceeds limit of 1048576 bytes"),
        "{stream_size_err}"
    );

    let stall_listener = TcpListener::bind("127.0.0.1:0").expect("bind stall server");
    let stall_addr = stall_listener.local_addr().expect("stall addr");
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let stall_handle = std::thread::spawn(move || {
        let _ = ready_tx.send(());
        if let Ok((mut stream, _)) = stall_listener.accept() {
            drain_http_request_headers(&mut stream);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 128\r\n\r\npartial");
            let _ = stream.flush();
            // Keep the socket open until the client surfaces its read timeout so heavy CI load
            // never turns a stalled response into a premature TCP EOF (`IncompleteMessage`).
            let _ = release_rx.recv_timeout(Duration::from_secs(10));
        }
    });
    ready_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("stall server thread ready");
    let fast_transport = ReqwestUpdateTransport::with_timeouts(
        "0.3.1",
        false,
        Duration::from_secs(2),
        Duration::from_millis(80),
    )
    .expect("fast timeout transport");
    let stall_raw = ["http", "://", &stall_addr.to_string(), "/stall.json"].concat();
    let stall_url = Url::parse(&stall_raw).expect("stall url");
    let timeout_err = fast_transport
        .fetch_manifest(&stall_url)
        .expect_err("stalled stream must time out");
    drop(release_tx);
    let _ = stall_handle.join();
    assert!(
        timeout_err.to_string().contains("timed out"),
        "{timeout_err}"
    );
}

#[test]
fn startup_cleans_orphaned_pending_and_tmp_staging_while_preserving_baseline() {
    let root = TempTree::new();
    let platform = current_manifest_platform();
    let cache = BaselineCache::new(root.path());
    cache
        .store("0.3.0", platform, "spark-0.3.0.dmg", b"verified-baseline")
        .expect("seed baseline");

    let orphan_pending = root.path().join("0.3.1.pending");
    let orphan_stage = root.path().join(".spark-app-stage-999-deadbeef-0");
    let orphan_backup = root.path().join(".spark-app-backup-999-deadbeef-1");
    let orphan_tmp_file = root.path().join(".manifest.json.999.tmp");
    let version_with_tmp = root.path().join("0.3.1");
    let baseline_tmp = cache.dir().join(".baseline.json.999.tmp");

    fs::create_dir_all(&orphan_pending).expect("pending dir");
    fs::write(orphan_pending.join("partial.bin"), b"half").expect("pending file");
    fs::create_dir_all(&orphan_stage).expect("stage dir");
    fs::create_dir_all(&orphan_backup).expect("backup dir");
    fs::write(&orphan_tmp_file, b"tmp").expect("tmp file");
    fs::create_dir_all(&version_with_tmp).expect("version dir");
    fs::write(version_with_tmp.join(".Spark.dmg.123.tmp"), b"tmp").expect("version tmp");
    fs::write(&baseline_tmp, b"stale").expect("baseline tmp");

    let loopback_manifest = ["http", "://", "127.0.0.1:9/manifest.json"].concat();
    let _updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        loopback_manifest,
        root.path(),
        None,
    ))
    .expect("startup cleans staging");

    assert!(!orphan_pending.exists());
    assert!(!orphan_stage.exists());
    assert!(!orphan_backup.exists());
    assert!(!orphan_tmp_file.exists());
    assert!(
        !version_with_tmp.exists(),
        "empty version dir after tmp sweep should be removed"
    );
    assert!(!baseline_tmp.exists());
    assert_eq!(
        cache.load_matching("0.3.0", platform).as_deref(),
        Some(b"verified-baseline".as_slice())
    );

    cleanup_orphaned_staging(&root.path().join("non-existent-subdir"));
}
