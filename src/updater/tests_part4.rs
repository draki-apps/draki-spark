#![allow(unused_imports)]
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, BlockMap, ByteRange, ChunkerConfig, InstallSummary, PlatformRelease,
    UpdateCheckResult, UpdateInstaller, UpdateListener, UpdateProgress, UpdateTransport,
    UpdaterConfig, UpdaterEngine, UpdaterError, UpdaterPlugin, compute_sha256_hex,
};
use draki_runtime::{AppCommand, AppLifecycle, DrakiPlugin, EngineKind};
use semver::Version;
use serde_json::json;

use super::engine::*;
use super::http::*;
use super::package::*;
use super::state::*;
use super::tests_part1::*;
use super::tests_part2::*;
use super::tests_part3::*;
use super::transport::*;

#[test]
pub(super) fn downgrade_is_rejected() {
    let manifest = manifest_bytes(
        "0.0.1",
        "too old",
        release_value(
            "https://example.com/Spark.dmg",
            &"cd".repeat(32),
            4,
            None,
            None,
        ),
    );
    let mut files = HashMap::new();
    files.insert("/manifest.json".to_owned(), manifest);
    let server = MockServer::start(files);
    let install_dir = TempTree::new();
    let updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest.json"),
        install_dir.path(),
        None,
    ))
    .expect("updater");
    let state = drive(updater.check_for_updates());
    assert_eq!(state.status, "error", "{}", state.message);
    assert!(
        state.message.contains("refusing downgrade"),
        "{}",
        state.message
    );
    assert!(state.message.contains(env!("CARGO_PKG_VERSION")));
    assert!(state.message.contains("0.0.1"));
    assert_spark_user_agent(&server);
    assert!(updater.recorded_launches().is_empty());
}
#[test]
pub(super) fn unsafe_filenames_are_rejected() {
    let dir = TempTree::new();
    let installer = SparkPackageInstaller::dry_run(dir.path());
    let bad_urls = [
        "https://updates.example/releases/%2e%2e%2f%2e%2e%2fsecret.dmg",
        "https://updates.example/releases/..%5c..%5csecret.exe",
        "../secret.dmg",
        "https://updates.example/releases/foo%2f..%2fsecret.dmg",
        "https://updates.example/releases/Spark..dmg",
        "",
        "https://updates.example/releases/%2e%2e",
    ];
    for url in bad_urls {
        let error = installer
            .install_package(&sample_update(url, "0.2.0"), b"nope")
            .expect_err(url);
        assert!(
            error.to_string().contains("unsafe update filename"),
            "{url} -> {error}"
        );
    }
    assert_dir_empty(dir.path());
    let name = package_name("Spark-0.2.0");
    let safe = format!("https://updates.example/releases/{name}");
    installer
        .install_package(&sample_update(&safe, "0.2.0"), b"safe")
        .expect("safe filename installs");
    let installed = std::fs::read(dir.path().join("0.2.0").join(&name)).expect("bytes");
    assert_eq!(installed, b"safe");
    assert!(!dir.path().join("secret.dmg").exists());
    assert_eq!(installer.launches().len(), 1);
    assert_no_shell(&installer.launches()[0]);
}
