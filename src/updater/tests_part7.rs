use std::collections::HashMap;
use std::fs;
use std::io::Cursor;

use draki_plugin_updater::{InstallSummary, compute_sha256_hex};
#[cfg(unix)]
use draki_plugin_updater::{UpdateInstaller, UpdaterError};
use updater_plus::{BlockMap, ChunkerConfig};

use super::baseline::BaselineCache;
use super::engine::{SparkUpdater, SparkUpdaterSettings};
#[cfg(unix)]
use super::fs_util::write_atomic;
#[cfg(unix)]
use super::package::SparkPackageInstaller;
use super::state::format_install_message;
use super::tests_part1::{MockServer, TempTree, drive, package_name};
#[cfg(unix)]
use super::tests_part2::sample_update;
use super::tests_part2::{deterministic_bytes, manifest_bytes, release_value};
#[cfg(unix)]
use super::transport::DEFAULT_RELEASE_BASE_URL;
use super::transport::current_manifest_platform;

#[test]
fn delta_telemetry_formats_savings_and_corrupt_baseline_self_heals_on_disk() {
    let diff_msg = format_install_message(
        &InstallSummary {
            downloaded_bytes: 16 * 1024,
            reused_bytes: 48 * 1024,
            total_bytes: 64 * 1024,
            used_differential: true,
        },
        true,
        true,
    );
    assert!(diff_msg.contains("differential"), "{diff_msg}");
    assert!(diff_msg.contains("48.0 KiB"), "{diff_msg}");
    assert!(diff_msg.contains("75.0%"), "{diff_msg}");

    let fallback_msg = format_install_message(
        &InstallSummary {
            downloaded_bytes: 64 * 1024,
            reused_bytes: 0,
            total_bytes: 64 * 1024,
            used_differential: false,
        },
        true,
        true,
    );
    assert!(
        fallback_msg.contains("full download fallback"),
        "{fallback_msg}"
    );

    let no_base_msg = format_install_message(
        &InstallSummary {
            downloaded_bytes: 64 * 1024,
            reused_bytes: 0,
            total_bytes: 64 * 1024,
            used_differential: false,
        },
        true,
        false,
    );
    assert!(no_base_msg.contains("no cached baseline"), "{no_base_msg}");

    let temp = TempTree::new();
    let cache = BaselineCache::new(temp.path());
    let platform = current_manifest_platform();

    fs::create_dir_all(cache.dir()).expect("dir");
    fs::write(cache.dir().join("orphan.dmg"), b"partial").expect("orphan");
    assert!(cache.load_matching("1.0.0", platform).is_none());
    assert!(
        !cache.dir().exists(),
        "missing metadata must self-heal baseline dir"
    );

    cache
        .store("1.0.0", platform, "spark-1.0.0.dmg", b"good")
        .expect("store");
    fs::remove_file(cache.dir().join("spark-1.0.0.dmg")).expect("remove archive");
    assert!(cache.load_matching("1.0.0", platform).is_none());
    assert!(
        !cache.dir().exists(),
        "dangling baseline.json must self-heal"
    );

    fs::write(cache.dir(), b"not-a-directory").expect("corrupt baseline path as file");
    assert!(cache.load_matching("1.0.0", platform).is_none());
    assert!(!cache.dir().exists(), "file-as-dir baseline must self-heal");
    cache
        .store("1.1.0", platform, "spark-1.1.0.dmg", b"recovered")
        .expect("re-seed after self-heal");
    assert_eq!(
        cache.load_matching("1.1.0", platform).as_deref(),
        Some(b"recovered".as_slice())
    );
}

#[test]
fn corrupt_baseline_falls_back_to_full_download_and_reseeds_cache() {
    let temp = TempTree::new();
    let cache = BaselineCache::new(temp.path());
    let platform = current_manifest_platform();
    fs::write(cache.dir(), b"not-a-directory").expect("corrupt baseline path as file");

    let chunker = ChunkerConfig {
        min_size: 4 * 1024,
        avg_size: 8 * 1024,
        max_size: 16 * 1024,
    };
    let pkg_v2 = deterministic_bytes(32 * 1024, 0xCAFE_1234);
    let bm_v2 = BlockMap::generate(Cursor::new(pkg_v2.as_slice()), "file", chunker)
        .expect("bm")
        .blockmap
        .to_gzip_bytes()
        .expect("gz");
    let pkg_name = package_name("Spark-1.1.0");
    let mut files = HashMap::new();
    files.insert(format!("/{pkg_name}"), pkg_v2.clone());
    files.insert("/v2.blockmap".to_owned(), bm_v2.clone());
    files.insert(
        "/manifest.json".to_owned(),
        manifest_bytes(
            "1.1.0",
            "Self-healed fallback",
            release_value(
                &pkg_name,
                &compute_sha256_hex(&pkg_v2),
                u64::try_from(pkg_v2.len()).expect("len"),
                Some("v2.blockmap"),
                Some(&compute_sha256_hex(&bm_v2)),
            ),
        ),
    );
    let server = MockServer::start(files);
    let updater = SparkUpdater::with_settings(
        SparkUpdaterSettings::insecure_dry_run(server.url("/manifest.json"), temp.path(), None)
            .with_current_version("1.0.0"),
    )
    .expect("updater");
    let state = drive(updater.download_and_install_latest());
    assert_eq!(state.status, "installed", "{}", state.message);
    assert!(!state.used_differential);
    assert!(
        state.message.contains("no cached baseline"),
        "{}",
        state.message
    );
    assert_eq!(
        cache.load_matching("1.1.0", platform).as_deref(),
        Some(pkg_v2.as_slice())
    );
}

#[cfg(unix)]
#[test]
fn package_install_and_write_atomic_refuse_symlinked_targets_and_rollback_failed_launch() {
    use std::os::unix::fs::symlink;

    let temp = TempTree::new();
    let real_outside = temp.path().join("outside-target.bin");
    fs::write(&real_outside, b"untouched").expect("outside");

    let stage_dir = temp.path().join("stage");
    fs::create_dir_all(&stage_dir).expect("stage");
    let link_dest = stage_dir.join("Spark.AppImage");
    symlink(&real_outside, &link_dest).expect("symlink file");

    let err = write_atomic(&stage_dir, "Spark.AppImage", b"overwrite")
        .expect_err("write_atomic must refuse symlinked destination");
    assert!(err.to_string().contains("symlink"), "{err}");
    assert_eq!(fs::read(&real_outside).expect("outside"), b"untouched");

    let real_root = temp.path().join("real-updates");
    fs::create_dir_all(&real_root).expect("real root");
    let symlink_root = temp.path().join("linked-updates");
    symlink(&real_root, &symlink_root).expect("symlink root");
    let name = package_name("Spark-0.4.0");
    let update = sample_update(&format!("{DEFAULT_RELEASE_BASE_URL}/{name}"), "0.4.0");
    let bad_installer = SparkPackageInstaller::dry_run(&symlink_root);
    let root_err = bad_installer
        .install_package(&update, b"payload")
        .expect_err("symlinked updates_root must be rejected");
    assert!(root_err.to_string().contains("symlink"), "{root_err}");

    let clean_root = temp.path().join("clean-updates");
    let failing_installer = SparkPackageInstaller::dry_run(&clean_root).with_launcher(|_| {
        Err(UpdaterError::InstallFailed(
            "simulated relaunch failure".to_owned(),
        ))
    });
    let launch_err = failing_installer
        .install_package(&update, b"payload")
        .expect_err("failing launch must propagate");
    assert!(
        launch_err
            .to_string()
            .contains("simulated relaunch failure"),
        "{launch_err}"
    );
    assert!(!clean_root.join("0.4.0").exists());
    assert!(
        BaselineCache::new(&clean_root)
            .load_matching("0.4.0", current_manifest_platform())
            .is_none()
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_swap_refuses_symlinked_app_and_rolls_back_previous_bundle_on_relaunch_failure() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::process::Command;

    let work = TempTree::new();
    let apps_dir = work.path().join("Applications");
    let cache_dir = work.path().join("cache");
    fs::create_dir_all(&apps_dir).expect("apps dir");

    let build_app = |dir: &std::path::Path, ver: &str| {
        let app = dir.join("Spark.app");
        let macos = app.join("Contents").join("MacOS");
        let res = app.join("Contents").join("Resources");
        fs::create_dir_all(&macos).expect("macos");
        fs::create_dir_all(&res).expect("res");
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>spark</string>\
             <key>CFBundleIdentifier</key><string>dev.draki.spark.test</string>\
             <key>CFBundleName</key><string>Spark</string>\
             <key>CFBundlePackageType</key><string>APPL</string>\
             <key>CFBundleShortVersionString</key><string>{ver}</string>\
             <key>CFBundleVersion</key><string>{ver}</string>\
             </dict></plist>\n"
        );
        fs::write(app.join("Contents").join("Info.plist"), plist).expect("plist");
        let bin = macos.join("spark");
        fs::write(&bin, fs::read("/usr/bin/true").expect("true")).expect("bin");
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
        fs::write(res.join("version.txt"), ver.as_bytes()).expect("ver");
        let sign = Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(&app)
            .status()
            .expect("sign");
        assert!(sign.success());
        app
    };

    let v1_stage = work.path().join("v1");
    let v1_built = build_app(&v1_stage, "0.1.0");
    let real_app = apps_dir.join("Spark.app");
    fs::rename(v1_built, &real_app).expect("move v1");

    let v2_stage = work.path().join("v2");
    let _v2_built = build_app(&v2_stage, "0.2.0");
    let archive = work.path().join("spark-macos-aarch64.app.tar.gz");
    let pack = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&v2_stage)
        .arg("Spark.app")
        .status()
        .expect("tar");
    assert!(pack.success());
    let archive_bytes = fs::read(&archive).expect("archive bytes");
    let update = sample_update(
        &format!("{DEFAULT_RELEASE_BASE_URL}/spark-macos-aarch64.app.tar.gz"),
        "0.2.0",
    );

    let symlink_app = work.path().join("SymlinkSpark.app");
    symlink(&real_app, &symlink_app).expect("symlink .app");
    let sym_installer =
        SparkPackageInstaller::dry_run(&cache_dir).with_macos_target_app(&symlink_app);
    let sym_err = sym_installer
        .install_package(&update, &archive_bytes)
        .expect_err("symlinked target .app must be refused");
    assert!(sym_err.to_string().contains("symlink"), "{sym_err}");
    assert_eq!(
        fs::read(real_app.join("Contents/Resources/version.txt")).expect("v1 intact"),
        b"0.1.0"
    );

    let rollback_installer = SparkPackageInstaller::dry_run(&cache_dir)
        .with_macos_target_app(&real_app)
        .with_launcher(|_| {
            Err(UpdaterError::InstallFailed(
                "relaunch open failed".to_owned(),
            ))
        });
    let rb_err = rollback_installer
        .install_package(&update, &archive_bytes)
        .expect_err("relaunch error must trigger rollback");
    assert!(
        rb_err.to_string().contains("relaunch open failed"),
        "{rb_err}"
    );
    assert_eq!(
        fs::read(real_app.join("Contents/Resources/version.txt")).expect("rolled back to v1"),
        b"0.1.0"
    );
    assert!(
        BaselineCache::new(&cache_dir)
            .load_matching("0.2.0", current_manifest_platform())
            .is_none(),
        "failed relaunch must not cache rolled-back version"
    );
    for entry in fs::read_dir(&apps_dir).expect("read apps_dir").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert_eq!(name, "Spark.app", "unexpected leftover staging dir {name}");
    }
}
