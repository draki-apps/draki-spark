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
use super::transport::*;

pub(super) fn release_value(
    url: &str,
    sha256: &str,
    size: u64,
    blockmap_url: Option<&str>,
    blockmap_sha256: Option<&str>,
) -> serde_json::Value {
    let mut value = json!({
        "url": url,
        "sha256": sha256,
        "size": size,
    });
    if let Some(blockmap_url) = blockmap_url {
        value["blockmap_url"] = json!(blockmap_url);
    }
    if let Some(blockmap_sha256) = blockmap_sha256 {
        value["blockmap_sha256"] = json!(blockmap_sha256);
    }
    value
}
pub(super) fn manifest_bytes(version: &str, notes: &str, release: serde_json::Value) -> Vec<u8> {
    let platform = current_manifest_platform();
    serde_json::to_vec(&json!({
        "version": version,
        "notes": notes,
        "pub_date": "2026-12-31T00:00:00Z",
        "platforms": { platform: release }
    }))
    .expect("manifest json")
}
pub(super) fn assert_spark_user_agent(server: &MockServer) {
    let expected = format!("draki-spark/{}", env!("CARGO_PKG_VERSION"));
    assert!(
        server.user_agents().iter().any(|agent| agent == &expected),
        "expected {expected}, saw {:?}",
        server.user_agents()
    );
}
pub(super) fn deterministic_bytes(len: usize, mut state: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        out.push(state.to_le_bytes()[0]);
    }
    out
}
pub(super) fn sample_update(url: &str, version: &str) -> AvailableUpdate {
    AvailableUpdate {
        current_version: Version::parse("0.1.0").expect("current"),
        target_version: Version::parse(version).expect("target"),
        notes: String::new(),
        pub_date: None,
        platform_key: current_manifest_platform().to_owned(),
        release: PlatformRelease {
            url: url.to_owned(),
            sha256: "ab".repeat(32),
            size: 4,
            blockmap_url: None,
            blockmap_sha256: None,
            signature: None,
            manifest_signature: None,
        },
    }
}
#[test]
pub(super) fn manifest_url_uses_host_platform_triple() {
    let cases = [
        ("macos", "aarch64", "macos-aarch64"),
        ("macos", "x86_64", "macos-x86_64"),
        ("linux", "x86_64", "linux-x86_64"),
        ("linux", "aarch64", "linux-aarch64"),
        ("windows", "x86_64", "windows-x86_64"),
        ("windows", "aarch64", "windows-aarch64"),
    ];
    for (os, arch, expected) in cases {
        assert_eq!(manifest_platform_for(os, arch), expected);
    }
    assert_eq!(manifest_platform_for("freebsd", "x86_64"), "unknown");
    let platform = current_manifest_platform();
    assert_eq!(
        platform,
        manifest_platform_for(std::env::consts::OS, std::env::consts::ARCH)
    );
    assert_ne!(platform, "unknown");
    let url = default_manifest_url();
    assert_eq!(
        url,
        format!("{DEFAULT_RELEASE_BASE_URL}/update-manifest-{platform}.json")
    );
    assert!(url.starts_with("https://"));

    let updater = SparkUpdater::with_default_manifest().expect("default manifest updater");
    assert_eq!(updater.snapshot().status, "idle");
    assert_eq!(
        updater.snapshot().current_version,
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(DrakiPlugin::name(&updater.plugin()), "updater");

    let transport = ReqwestUpdateTransport::new(env!("CARGO_PKG_VERSION")).expect("transport");
    let error = transport
        .fetch_manifest(&url::Url::parse("http://127.0.0.1/update-manifest.json").expect("url"))
        .expect_err("plaintext URL must be rejected before connect");
    assert!(error.to_string().contains("HTTPS is required"), "{error}");
}
#[test]
pub(super) fn launch_plans_use_argv_and_never_a_shell() {
    let dmg = plan_package_launch(Path::new("/tmp/Spark.dmg"), "macos").expect("dmg");
    assert_eq!(dmg.program, "/usr/bin/open");
    assert_eq!(dmg.args, vec!["/tmp/Spark.dmg".to_owned()]);
    let pkg = plan_package_launch(Path::new("/tmp/Spark.pkg"), "macos").expect("pkg");
    assert_eq!(pkg.program, "/usr/bin/open");

    let exe = plan_package_launch(Path::new("/tmp/Spark-setup.exe"), "windows").expect("exe");
    assert_eq!(exe.program, "/tmp/Spark-setup.exe");
    assert!(exe.args.is_empty());
    let msi = plan_package_launch(Path::new("/tmp/Spark.msi"), "windows").expect("msi");
    assert_eq!(msi.program, "msiexec");
    assert_eq!(msi.args, vec!["/i".to_owned(), "/tmp/Spark.msi".to_owned()]);

    let appimage =
        plan_package_launch(Path::new("/opt/Spark.AppImage"), "linux").expect("appimage");
    assert!(appimage.make_executable);
    assert_eq!(appimage.program, "/opt/Spark.AppImage");
    assert!(appimage.args.is_empty());
    let deb = plan_package_launch(Path::new("/opt/Spark.deb"), "linux").expect("deb");
    assert_eq!(deb.program, "xdg-open");
    assert_eq!(deb.args, vec!["/opt".to_owned()]);
    let rpm = plan_package_launch(Path::new("/opt/Spark.rpm"), "linux").expect("rpm");
    assert_eq!(rpm.program, "xdg-open");
    assert_eq!(rpm.args, vec!["/opt".to_owned()]);

    for plan in [&dmg, &pkg, &exe, &msi, &appimage, &deb, &rpm] {
        assert_no_shell(plan);
    }
    assert!(plan_package_launch(Path::new("/tmp/Spark.txt"), "macos").is_err());
}
pub(super) fn assert_no_shell(plan: &LaunchRequest) {
    let program = plan.program.to_ascii_lowercase();
    assert!(!program.ends_with("/sh") && !program.ends_with("cmd.exe"));
    assert!(
        plan.args
            .iter()
            .all(|arg| arg != "-c" && arg != "/c" && arg != "/C")
    );
}
#[cfg(unix)]
#[test]
pub(super) fn appimage_file_mode_is_executable() {
    let dir = TempTree::new();
    let path = dir.path().join("Spark.AppImage");
    std::fs::write(&path, b"spark").expect("write");
    make_executable(&path).expect("chmod");
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}
#[test]
pub(super) fn verifying_key_accepts_only_64_hex_chars() {
    let key = parse_ed25519_verifying_key_hex(&"ab".repeat(32)).expect("key");
    assert_eq!(key[0], 0xab);
    assert_eq!(key[31], 0xab);
    assert!(parse_ed25519_verifying_key_hex("abcd").is_none());
    assert!(parse_ed25519_verifying_key_hex(&"zz".repeat(32)).is_none());
    assert!(parse_ed25519_verifying_key_hex(&format!(" {}", "ab".repeat(32))).is_some());
    let settings = SparkUpdaterSettings::production(
        "https://github.com/draki-apps/spark/releases/latest/download/manifest.json",
    );
    assert_eq!(settings.verifying_key, compile_time_verifying_key());
    assert!(!settings.allow_insecure_http);
}
#[test]
pub(super) fn release_urls_stay_on_github_hosts_unless_tests_opt_into_http() {
    let trusted = [
        "https://github.com/draki-apps/spark/releases/download/v1/app.json",
        "https://objects.githubusercontent.com/github-production-release-asset/a",
        "https://release-assets.githubusercontent.com/github-production-release-asset/a",
        "https://cdn.githubusercontent.com/a",
    ];
    for raw in trusted {
        let url = url::Url::parse(raw).expect("url");
        assert!(release_url_allowed(&url, false).is_ok(), "{raw}");
    }
    let rejected = [
        "https://example.com/Spark.dmg",
        "https://github.com.evil.example/a",
        "https://objects.githubusercontent.com.evil.example/a",
        "http://github.com/draki-apps/spark/releases/a",
        "https://127.0.0.1/manifest.json",
    ];
    for raw in rejected {
        let url = url::Url::parse(raw).expect("url");
        assert!(release_url_allowed(&url, false).is_err(), "{raw}");
    }
    let loopback = url::Url::parse("http://127.0.0.1:9/manifest.json").expect("loopback");
    assert!(release_url_allowed(&loopback, true).is_ok());
    let plain = url::Url::parse("http://github.com/a").expect("http");
    let error = release_url_allowed(&plain, false).expect_err("http");
    assert!(error.contains("HTTPS is required"), "{error}");
}

pub(super) fn assert_dir_empty(path: &Path) {
    let mut entries = std::fs::read_dir(path).expect("read dir");
    assert!(entries.next().is_none(), "directory was not empty");
}
