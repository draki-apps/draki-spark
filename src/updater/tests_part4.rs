#![allow(unused_imports)]
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use draki_plugin_updater::{UpdateInstaller, compute_sha256_hex};
use updater_plus::{BlockMap, ChunkerConfig};

use super::baseline::{
    BASELINE_METADATA_FILE, BaselineCache, resolve_default_updates_root, resolve_updates_root_from,
};
use super::engine::{SparkUpdater, SparkUpdaterSettings};
use super::package::SparkPackageInstaller;
use super::tests_part1::{MockServer, TempTree, drive, package_name};
use super::tests_part2::{
    assert_dir_empty, assert_no_shell, assert_spark_user_agent, deterministic_bytes,
    manifest_bytes, release_value, sample_update,
};
use super::transport::current_manifest_platform;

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
    let installed = fs::read(dir.path().join("0.2.0").join(&name)).expect("bytes");
    assert_eq!(installed, b"safe");
    assert!(!dir.path().join("secret.dmg").exists());
    assert_eq!(installer.launches().len(), 1);
    assert_no_shell(&installer.launches()[0]);

    let cache = BaselineCache::new(dir.path());
    assert_eq!(
        cache
            .load_matching("0.2.0", current_manifest_platform())
            .as_deref(),
        Some(b"safe".as_slice())
    );
}

#[test]
pub(super) fn baseline_cache_writes_reads_and_bounds_to_single_archive() {
    let temp = TempTree::new();
    let cache = BaselineCache::new(temp.path());
    let platform = current_manifest_platform();

    let v1_bytes = b"spark-v1-compressed-archive";
    let meta1 = cache
        .store("0.1.0", platform, "spark-0.1.0.dmg", v1_bytes)
        .expect("store v1");
    assert_eq!(meta1.version, "0.1.0");
    assert_eq!(meta1.platform, platform);
    assert_eq!(meta1.filename, "spark-0.1.0.dmg");
    assert_eq!(meta1.sha256, compute_sha256_hex(v1_bytes));
    assert_eq!(
        cache.load_matching("0.1.0", platform).as_deref(),
        Some(v1_bytes.as_slice())
    );

    let v2_bytes = b"spark-v2-compressed-archive-next";
    let meta2 = cache
        .store("0.2.0", platform, "spark-0.2.0.dmg", v2_bytes)
        .expect("store v2");
    assert_eq!(cache.read_metadata(), Some(meta2));
    assert!(!cache.dir().join("spark-0.1.0.dmg").exists());
    assert!(cache.dir().join("spark-0.2.0.dmg").is_file());

    let mut names: Vec<String> = fs::read_dir(cache.dir())
        .expect("read baseline dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            BASELINE_METADATA_FILE.to_owned(),
            "spark-0.2.0.dmg".to_owned()
        ]
    );

    assert!(
        cache
            .store("0.3.0", platform, BASELINE_METADATA_FILE, b"collision")
            .is_err()
    );
}

#[test]
pub(super) fn baseline_cache_rejects_stale_and_corrupt_entries() {
    let temp = TempTree::new();
    let cache = BaselineCache::new(temp.path());
    let platform = current_manifest_platform();
    let payload = b"verified-archive-payload";

    cache
        .store("1.2.0", platform, "spark-1.2.0.dmg", payload)
        .expect("store");
    assert!(cache.load_matching("1.3.0", platform).is_none());
    assert!(cache.load_matching("1.2.0", "other-platform").is_none());
    assert_eq!(
        cache.load_matching("1.2.0", platform).as_deref(),
        Some(payload.as_slice())
    );

    // Corrupting the cached archive triggers SHA-256 rejection and cleanup.
    fs::write(cache.dir().join("spark-1.2.0.dmg"), b"tampered-bytes").expect("tamper");
    assert!(cache.load_matching("1.2.0", platform).is_none());
    assert!(!cache.dir().exists());

    // Malformed metadata JSON or unsafe metadata filenames also fall back cleanly.
    fs::create_dir_all(cache.dir()).expect("recreate");
    fs::write(cache.metadata_path(), b"{not-json").expect("bad json");
    assert!(cache.load_matching("1.2.0", platform).is_none());
    assert!(!cache.dir().exists());

    fs::create_dir_all(cache.dir()).expect("recreate");
    fs::write(
        cache.metadata_path(),
        r#"{"version":"1.2.0","platform":"macos-aarch64","sha256":"00","filename":"../evil"}"#,
    )
    .expect("unsafe json");
    assert!(cache.load_matching("1.2.0", "macos-aarch64").is_none());
    assert!(!cache.dir().exists());
}

#[test]
pub(super) fn updates_root_respects_overrides_and_config_dir() {
    let temp = TempTree::new();
    let explicit = temp.path().join("explicit");
    let config = temp.path().join("spark-cfg");
    let sys_cache = temp.path().join("sys-cache");

    let resolved_explicit = resolve_updates_root_from(
        Some(&explicit),
        Some(&config.to_string_lossy()),
        Some(sys_cache.clone()),
    )
    .expect("explicit");
    assert_eq!(resolved_explicit, explicit);

    let resolved_cfg = resolve_updates_root_from(
        None,
        Some(&config.to_string_lossy()),
        Some(sys_cache.clone()),
    )
    .expect("spark config dir");
    assert_eq!(resolved_cfg, config.join("updates"));

    let resolved_sys =
        resolve_updates_root_from(None, Some("   "), Some(sys_cache.clone())).expect("sys cache");
    assert_eq!(resolved_sys, sys_cache.join("spark").join("updates"));

    assert!(resolve_updates_root_from(None, None, None).is_err());
}

#[test]
pub(super) fn default_updates_root_isolates_parallel_threads_and_cleans_up_on_drop() {
    use std::collections::HashSet;
    use std::sync::{Arc, Barrier};

    let shared_installer = Arc::new(SparkPackageInstaller::system());
    let barrier = Arc::new(Barrier::new(8));
    let mut handles = Vec::new();
    for idx in 0..8usize {
        let sync = Arc::clone(&barrier);
        let shared = Arc::clone(&shared_installer);
        handles.push(std::thread::spawn(move || {
            sync.wait();
            let shared_path = shared.updates_root().expect("shared installer root");
            assert!(shared_path.is_dir(), "winning shared root must remain live");
            fs::write(shared_path.join(format!("shared-{idx}.txt")), b"ok").expect("shared write");

            let direct = resolve_default_updates_root().expect("default root");
            let direct_path = direct.path().to_path_buf();
            assert!(direct_path.is_dir());
            fs::write(direct_path.join("marker.txt"), format!("direct-{idx}")).expect("marker");

            let installer = SparkPackageInstaller::system();
            let inst_first = installer.updates_root().expect("installer root 1");
            let inst_second = installer.updates_root().expect("installer root 2");
            assert_eq!(inst_first, inst_second);
            assert_ne!(direct_path, inst_first);
            assert_ne!(shared_path, inst_first);
            fs::write(inst_first.join("inst.txt"), format!("inst-{idx}")).expect("inst marker");
            drop(direct);
            drop(installer);
            (direct_path, inst_first, shared_path)
        }));
    }
    let mut seen = HashSet::new();
    let mut shared_paths = HashSet::new();
    for handle in handles {
        let (direct_path, inst_path, shared_path) = handle.join().expect("thread join");
        assert!(!direct_path.exists(), "leaked {}", direct_path.display());
        assert!(!inst_path.exists(), "leaked {}", inst_path.display());
        assert!(seen.insert(direct_path));
        assert!(seen.insert(inst_path));
        shared_paths.insert(shared_path);
    }
    assert_eq!(shared_paths.len(), 1);
    let winning_shared = shared_paths.into_iter().next().expect("winning path");
    assert!(winning_shared.is_dir());
    drop(shared_installer);
    assert!(
        !winning_shared.exists(),
        "leaked {}",
        winning_shared.display()
    );
}

#[test]
pub(super) fn multi_hop_updates_bootstrap_full_then_reuse_cached_baseline_chunks() {
    let chunker = ChunkerConfig {
        min_size: 4 * 1024,
        avg_size: 8 * 1024,
        max_size: 16 * 1024,
    };
    let v2_pkg = deterministic_bytes(64 * 1024, 0x1122_3344);
    let mut v3_pkg = v2_pkg.clone();
    for byte in &mut v3_pkg[24_000..24_048] {
        *byte ^= 0x5c;
    }

    let v2_bm = BlockMap::generate(Cursor::new(v2_pkg.as_slice()), "file", chunker)
        .expect("v2 bm")
        .blockmap
        .to_gzip_bytes()
        .expect("v2 bm gz");
    let v3_bm = BlockMap::generate(Cursor::new(v3_pkg.as_slice()), "file", chunker)
        .expect("v3 bm")
        .blockmap
        .to_gzip_bytes()
        .expect("v3 bm gz");

    let pkg_v2_name = package_name("Spark-1.1.0");
    let pkg_v3_name = package_name("Spark-1.2.0");
    let v2_sha = compute_sha256_hex(&v2_pkg);
    let v3_sha = compute_sha256_hex(&v3_pkg);
    let v2_bm_sha = compute_sha256_hex(&v2_bm);
    let v3_bm_sha = compute_sha256_hex(&v3_bm);

    let mut files = HashMap::new();
    files.insert(format!("/{pkg_v2_name}"), v2_pkg.clone());
    files.insert("/v2.blockmap".to_owned(), v2_bm);
    files.insert(
        "/manifest-v2.json".to_owned(),
        manifest_bytes(
            "1.1.0",
            "Bootstrap archive",
            release_value(
                &pkg_v2_name,
                &v2_sha,
                u64::try_from(v2_pkg.len()).expect("len"),
                Some("v2.blockmap"),
                Some(&v2_bm_sha),
            ),
        ),
    );
    files.insert(format!("/{pkg_v3_name}"), v3_pkg.clone());
    files.insert("/v3.blockmap".to_owned(), v3_bm);
    files.insert(
        "/manifest-v3.json".to_owned(),
        manifest_bytes(
            "1.2.0",
            "Differential archive",
            release_value(
                &pkg_v3_name,
                &v3_sha,
                u64::try_from(v3_pkg.len()).expect("len"),
                Some("v3.blockmap"),
                Some(&v3_bm_sha),
            ),
        ),
    );
    let server = MockServer::start(files);
    let shared_updates_root = TempTree::new();

    // Hop 1 (1.0.0 -> 1.1.0): no cached baseline yet -> graceful full download
    // (must NOT pass current_exe()) and persists 1.1.0 as next baseline.
    let hop1 = SparkUpdater::with_settings(
        SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest-v2.json"),
            shared_updates_root.path(),
            None,
        )
        .with_current_version("1.0.0"),
    )
    .expect("hop1 updater");
    let state1 = drive(hop1.download_and_install_latest());
    assert_eq!(state1.status, "installed", "{}", state1.message);
    assert!(
        !state1.used_differential,
        "first hop without cached archive must perform full download"
    );
    assert_eq!(
        state1.downloaded_bytes,
        u64::try_from(v2_pkg.len()).expect("len")
    );

    // Hop 2 (1.1.0 -> 1.2.0): loads cached 1.1.0 archive automatically from disk
    // without baseline_override, reuses FastCDC chunks, and rotates cache to 1.2.0.
    let hop2 = SparkUpdater::with_settings(
        SparkUpdaterSettings::insecure_dry_run(
            server.url("/manifest-v3.json"),
            shared_updates_root.path(),
            None,
        )
        .with_current_version("1.1.0"),
    )
    .expect("hop2 updater");
    let state2 = drive(hop2.download_and_install_latest());
    assert_eq!(state2.status, "installed", "{}", state2.message);
    assert!(
        state2.used_differential,
        "second hop must reuse cached 1.1.0 package chunks: {}",
        state2.message
    );
    assert!(state2.downloaded_bytes < state2.total_bytes);

    let cache = BaselineCache::new(shared_updates_root.path());
    let meta = cache.read_metadata().expect("rotated metadata");
    assert_eq!(meta.version, "1.2.0");
    assert_eq!(meta.filename, pkg_v3_name);
    assert_eq!(meta.sha256, v3_sha);
    assert!(!cache.dir().join(&pkg_v2_name).exists());
}
