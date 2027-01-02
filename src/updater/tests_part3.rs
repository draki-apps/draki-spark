#![allow(unused_imports)]
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, InstallSummary, PlatformRelease, UpdateCheckResult, UpdateInstaller,
    UpdateListener, UpdateProgress, UpdateTransport, UpdaterConfig, UpdaterEngine, UpdaterError,
    UpdaterPlugin, compute_sha256_hex,
};
use draki_runtime::{AppCommand, AppLifecycle, DrakiPlugin, EngineKind};
use semver::Version;
use serde_json::json;
use updater_plus::{BlockMap, ByteRange, ChunkerConfig};

use super::engine::*;
use super::http::*;
use super::package::*;
use super::state::*;
use super::tests_part1::*;
use super::tests_part2::*;
use super::transport::*;

#[test]
pub(super) fn mock_server_reports_up_to_date_and_emits_state() {
    let manifest = manifest_bytes(
        env!("CARGO_PKG_VERSION"),
        "already current",
        release_value(
            "https://example.com/Spark.dmg",
            &"ab".repeat(32),
            1,
            None,
            None,
        ),
    );
    let mut files = HashMap::new();
    files.insert("/manifest.json".to_owned(), manifest);
    let server = MockServer::start(files);
    let install_dir = TempTree::new();
    let lifecycle = AppLifecycle::new("Spark", "dev.draki.spark", EngineKind::Gpui);
    let commands = lifecycle.command_receiver();
    let mut settings = SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest.json"),
        install_dir.path(),
        None,
    );
    settings.app_handle = Some(lifecycle.handle());
    let updater = SparkUpdater::with_settings(settings).expect("updater");
    let state = drive(updater.check_for_updates());
    assert_eq!(state.status, "up_to_date");
    assert_eq!(state.current_version, env!("CARGO_PKG_VERSION"));
    assert!(state.available_version.is_empty());
    assert_eq!(state.message, "Up to date");
    assert_spark_user_agent(&server);

    let mut saw_checking = false;
    let mut saw_current = false;
    while let Ok(command) = commands.try_recv() {
        let AppCommand::Plugin(event) = command else {
            continue;
        };
        assert_eq!(event.plugin, "spark-updater");
        assert_eq!(event.kind, "state-changed");
        let parsed: SparkUpdateState = serde_json::from_str(&event.payload).expect("state json");
        match parsed.status.as_str() {
            "checking" => saw_checking = true,
            "up_to_date" => saw_current = true,
            other => panic!("unexpected status {other}"),
        }
    }
    assert!(saw_checking);
    assert!(saw_current);
}
#[test]
pub(super) fn mock_server_installs_differential_and_full_packages() {
    use std::io::Cursor;

    let chunker = ChunkerConfig {
        min_size: 4 * 1024,
        avg_size: 8 * 1024,
        max_size: 16 * 1024,
    };
    let baseline = deterministic_bytes(64 * 1024, 0x5A17_0A7E);
    let mut artifact = baseline.clone();
    for byte in &mut artifact[20_000..20_064] {
        *byte ^= 0xa5;
    }
    let map =
        BlockMap::generate(Cursor::new(artifact.as_slice()), "file", chunker).expect("blockmap");
    let blockmap = map.blockmap.to_gzip_bytes().expect("gzip blockmap");
    let blockmap_sha = compute_sha256_hex(&blockmap);
    let artifact_sha = compute_sha256_hex(&artifact);
    let full = b"spark-full-verified-package".to_vec();
    let full_sha = compute_sha256_hex(&full);
    let diff_name = package_name("Spark-diff");
    let full_name = package_name("Spark-full");
    let mut files = HashMap::new();
    files.insert(format!("/{diff_name}"), artifact.clone());
    files.insert("/Spark-diff.blockmap".to_owned(), blockmap);
    files.insert(format!("/{full_name}"), full.clone());
    files.insert(
        "/manifest-diff.json".to_owned(),
        manifest_bytes(
            "99.0.0",
            "Faster differential updates",
            release_value(
                &diff_name,
                &artifact_sha,
                u64::try_from(artifact.len()).expect("len"),
                Some("Spark-diff.blockmap"),
                Some(&blockmap_sha),
            ),
        ),
    );
    files.insert(
        "/manifest-full.json".to_owned(),
        manifest_bytes(
            "99.0.0",
            "Full package",
            release_value(
                &full_name,
                &full_sha,
                u64::try_from(full.len()).expect("len"),
                None,
                None,
            ),
        ),
    );
    let server = MockServer::start(files);
    let diff_dir = TempTree::new();
    let full_dir = TempTree::new();

    let diff_updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest-diff.json"),
        diff_dir.path(),
        Some(baseline),
    ))
    .expect("diff updater");
    let diff_state = drive(diff_updater.download_and_install_latest());
    assert_eq!(diff_state.status, "installed", "{}", diff_state.message);
    assert!(
        diff_state.used_differential,
        "expected a differential install, got {}",
        diff_state.message
    );
    assert!(diff_state.downloaded_bytes < diff_state.total_bytes);
    assert_eq!(
        diff_state.total_bytes,
        u64::try_from(artifact.len()).expect("len")
    );
    assert_eq!(diff_state.available_version, "99.0.0");
    assert_eq!(diff_state.release_notes, "Faster differential updates");
    assert_eq!(diff_state.progress_percent, 100);
    let diff_path = diff_dir.path().join("99.0.0").join(&diff_name);
    let installed = std::fs::read(&diff_path).expect("diff package");
    assert_eq!(installed, artifact);
    assert_eq!(compute_sha256_hex(&installed), artifact_sha);
    let launches = diff_updater.recorded_launches();
    assert_eq!(launches.len(), 1);
    assert_no_shell(&launches[0]);
    assert_host_launch(&launches[0], &diff_path);

    let full_updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest-full.json"),
        full_dir.path(),
        None,
    ))
    .expect("full updater");
    let full_state = drive(full_updater.download_and_install_latest());
    assert_eq!(full_state.status, "installed", "{}", full_state.message);
    assert!(
        !full_state.used_differential,
        "full package used a differential path: {}",
        full_state.message
    );
    assert_eq!(
        full_state.downloaded_bytes,
        u64::try_from(full.len()).expect("len")
    );
    assert_eq!(full_state.total_bytes, full_state.downloaded_bytes);
    assert_eq!(full_state.release_notes, "Full package");
    let full_path = full_dir.path().join("99.0.0").join(&full_name);
    let installed_full = std::fs::read(&full_path).expect("full package");
    assert_eq!(installed_full, full);
    assert_eq!(compute_sha256_hex(&installed_full), full_sha);
    assert_spark_user_agent(&server);
}
pub(super) fn assert_host_launch(plan: &LaunchRequest, installed: &Path) {
    let installed = installed.to_string_lossy().into_owned();
    match std::env::consts::OS {
        "macos" => {
            assert_eq!(plan.program, "/usr/bin/open");
            assert_eq!(plan.args, vec![installed]);
        }
        "windows" => {
            assert_eq!(plan.program, installed);
            assert!(plan.args.is_empty());
        }
        "linux" => {
            assert!(plan.make_executable);
            assert_eq!(plan.program, installed);
            assert!(plan.args.is_empty());
        }
        other => panic!("unsupported test host {other}"),
    }
}
#[test]
pub(super) fn sha256_mismatch_is_rejected_before_install() {
    let bytes = b"correct-bytes".to_vec();
    let mut wrong = compute_sha256_hex(&bytes);
    let flipped = if wrong.ends_with('a') { 'b' } else { 'a' };
    wrong.pop();
    wrong.push(flipped);
    let name = package_name("Spark-bad");
    let mut files = HashMap::new();
    files.insert(format!("/{name}"), bytes.clone());
    files.insert(
        "/manifest.json".to_owned(),
        manifest_bytes(
            "99.0.0",
            "tampered",
            release_value(
                &name,
                &wrong,
                u64::try_from(bytes.len()).expect("len"),
                None,
                None,
            ),
        ),
    );
    let server = MockServer::start(files);
    let dir = TempTree::new();
    let updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest.json"),
        dir.path(),
        None,
    ))
    .expect("updater");
    let state = drive(updater.download_and_install_latest());
    assert_eq!(state.status, "error", "{}", state.message);
    assert!(
        state.message.contains("SHA-256") && state.message.contains("mismatch"),
        "{}",
        state.message
    );
    assert!(updater.recorded_launches().is_empty());
    assert_dir_empty(dir.path());
}
