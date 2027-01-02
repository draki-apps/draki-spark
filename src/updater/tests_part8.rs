use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

#[cfg(target_os = "macos")]
use draki_plugin_updater::UpdateInstaller;
use draki_plugin_updater::compute_sha256_hex;
use updater_plus::{BlockMap, ChunkerConfig, MacosCodeSignVerifier, MacosSigningRequirement};

use super::archive_guard::{
    ArchiveLimits, copy_bounded, ensure_no_symlink_ancestors, validate_link_target,
    validate_relative_archive_str,
};
use super::differential::MAX_BLOCKMAP_JSON_BYTES;
use super::engine::{SparkUpdater, SparkUpdaterSettings};
use super::macos_bundle::validate_macos_app_archive_entries_with_limits;
use super::macos_verify::verify_extracted_bundle_tree_with_limits;
#[cfg(target_os = "macos")]
use super::package::SparkPackageInstaller;
use super::package::{PackageFormat, detect_package_format, plan_package_launch};
use super::tests_part1::{MockServer, TempTree, drive, package_name};
#[cfg(target_os = "macos")]
use super::tests_part2::sample_update;
use super::tests_part2::{assert_no_shell, deterministic_bytes, manifest_bytes, release_value};
#[cfg(target_os = "macos")]
use super::transport::DEFAULT_RELEASE_BASE_URL;
use super::transport::MAX_BLOCKMAP_BYTES;

#[test]
fn updater_plus_081_chunker_config_and_blockmap_bounds_align() {
    assert_eq!(MAX_BLOCKMAP_JSON_BYTES, 64 * 1024 * 1024);
    assert_eq!(MAX_BLOCKMAP_BYTES, MAX_BLOCKMAP_JSON_BYTES);

    let payload = deterministic_bytes(96 * 1024, 0x0801_2027);
    let default_bm =
        BlockMap::generate(Cursor::new(payload.as_slice()), "file", Default::default())
            .expect("default blockmap")
            .blockmap;
    assert_eq!(default_bm.chunker, None);
    assert_eq!(default_bm.chunker_config(), ChunkerConfig::default());

    let custom_cfg = ChunkerConfig {
        min_size: 4 * 1024,
        avg_size: 8 * 1024,
        max_size: 16 * 1024,
    };
    let custom_bm = BlockMap::generate(Cursor::new(payload.as_slice()), "file", custom_cfg)
        .expect("custom blockmap")
        .blockmap;
    assert_eq!(custom_bm.chunker, Some(custom_cfg));
    assert_eq!(custom_bm.chunker_config(), custom_cfg);

    let mut gz_with_trailing = custom_bm.to_gzip_bytes().expect("gzip blockmap");
    gz_with_trailing.extend_from_slice(b"trailing-garbage");
    let err = BlockMap::from_bytes(&gz_with_trailing)
        .expect_err("0.8.1 must reject trailing bytes after gzip stream");
    assert!(
        err.to_string().contains("trailing bytes"),
        "expected trailing-bytes error, got {err}"
    );
}

#[test]
fn trailing_bytes_in_gzipped_blockmap_cleanly_fall_back_to_full_download() {
    let baseline = deterministic_bytes(48 * 1024, 0xAAAA_5555);
    let mut target = baseline.clone();
    for byte in &mut target[16_384..16_416] {
        *byte ^= 0x3c;
    }
    let chunker = ChunkerConfig {
        min_size: 4 * 1024,
        avg_size: 8 * 1024,
        max_size: 16 * 1024,
    };
    let mut malformed_bm = BlockMap::generate(Cursor::new(target.as_slice()), "file", chunker)
        .expect("blockmap")
        .blockmap
        .to_gzip_bytes()
        .expect("gzip");
    malformed_bm.extend_from_slice(b"extra");

    let pkg_name = package_name("Spark-0.8.1");
    let mut files = HashMap::new();
    files.insert(format!("/{pkg_name}"), target.clone());
    files.insert("/Spark-0.8.1.blockmap".to_owned(), malformed_bm.clone());
    files.insert(
        "/manifest.json".to_owned(),
        manifest_bytes(
            "99.0.1",
            "Blockmap hardening fallback",
            release_value(
                &pkg_name,
                &compute_sha256_hex(&target),
                u64::try_from(target.len()).expect("len"),
                Some("Spark-0.8.1.blockmap"),
                Some(&compute_sha256_hex(&malformed_bm)),
            ),
        ),
    );
    let server = MockServer::start(files);
    let install_dir = TempTree::new();
    let updater = SparkUpdater::with_settings(SparkUpdaterSettings::insecure_dry_run(
        server.url("/manifest.json"),
        install_dir.path(),
        Some(baseline),
    ))
    .expect("updater");
    let state = drive(updater.download_and_install_latest());
    assert_eq!(state.status, "installed", "{}", state.message);
    assert!(
        !state.used_differential,
        "trailing-bytes blockmap must fall back to full download"
    );
    assert_eq!(
        fs::read(install_dir.path().join("99.0.1").join(&pkg_name)).expect("installed"),
        target
    );
}

#[test]
fn archive_guard_enforces_limits_case_collisions_link_bounds_and_tarzst_formats() {
    for (raw, expected) in [
        (
            "/tmp/spark-macos-aarch64.app.tar.zst",
            PackageFormat::MacosAppArchive,
        ),
        ("/tmp/Spark.APP.TZST", PackageFormat::MacosAppArchive),
    ] {
        assert_eq!(
            detect_package_format(Path::new(raw), "macos").expect(raw),
            expected
        );
        let plan = plan_package_launch(Path::new(raw), "macos").expect("launch plan");
        assert_eq!(plan.program, "/usr/bin/open");
        assert_no_shell(&plan);
    }
    assert!(detect_package_format(Path::new("/tmp/.app.tar.zst"), "macos").is_err());
    assert!(detect_package_format(Path::new("/tmp/spark.app.tar.zst"), "linux").is_err());

    // copy_bounded rejects streams exceeding max_bytes immediately.
    let mut reader = Cursor::new(vec![b'x'; 1025]);
    let mut sink = Vec::new();
    assert!(copy_bounded(&mut reader, &mut sink, 1024).is_err());

    // Archive entry count limit & case-insensitive APFS duplicate rejection.
    let tight = ArchiveLimits {
        max_entries: 2,
        max_total_bytes: 1024,
        max_single_file_bytes: 512,
    };
    let three_entries = [
        "Spark.app/",
        "Spark.app/Contents/",
        "Spark.app/Contents/Info.plist",
    ];
    assert!(validate_macos_app_archive_entries_with_limits(three_entries, tight).is_err());

    let case_collision = [
        "Spark.app/Contents/Info.plist",
        "Spark.app/Contents/Resources/Readme.txt",
        "Spark.app/Contents/Resources/readme.txt",
    ];
    assert!(
        validate_macos_app_archive_entries_with_limits(case_collision, ArchiveLimits::DEFAULT)
            .is_err()
    );

    // Windows drive prefix and link target boundary checks.
    assert!(validate_relative_archive_str("C:Spark.app/Contents/Info.plist").is_err());
    assert!(validate_relative_archive_str("Spark.app/C:evil/Info.plist").is_err());
    assert!(
        validate_link_target(
            Path::new("Spark.app/Contents/Resources/link"),
            Path::new("../Info.plist"),
            false,
            true,
        )
        .is_ok()
    );
    for bad_target in [
        "../..",
        "../../..",
        "/etc/passwd",
        r"..\Info.plist",
        "C:foo",
    ] {
        assert!(
            validate_link_target(
                Path::new("Spark.app/Contents/Resources/link"),
                Path::new(bad_target),
                false,
                true,
            )
            .is_err(),
            "expected link target `{bad_target}` to be rejected"
        );
    }

    // MacosCodeSignVerifier direct re-export verification.
    assert_eq!(
        MacosCodeSignVerifier::parse_designated_requirement(
            "# designated => cdhash H\"0123456789abcdef\"",
            ""
        )
        .expect("adhoc"),
        MacosSigningRequirement::AdHoc
    );
}

#[test]
fn bundle_verifier_enforces_byte_caps_and_symlink_ancestors() {
    let temp = TempTree::new();
    let stage = temp.path().join("stage");
    let app = stage.join("Spark.app");
    fs::create_dir_all(app.join("Contents/MacOS")).expect("dirs");
    fs::write(app.join("Contents/Info.plist"), b"<plist/>").expect("plist");
    fs::write(app.join("Contents/MacOS/spark"), vec![0u8; 64]).expect("bin");

    let exact_limits = ArchiveLimits {
        max_entries: 4,
        max_total_bytes: 72,
        max_single_file_bytes: 64,
    };
    assert!(verify_extracted_bundle_tree_with_limits(&stage, "Spark.app", exact_limits).is_ok());

    let small_file_cap = ArchiveLimits {
        max_entries: 100,
        max_total_bytes: 1024,
        max_single_file_bytes: 32,
    };
    let single_err = verify_extracted_bundle_tree_with_limits(&stage, "Spark.app", small_file_cap)
        .expect_err("single file cap must trigger");
    assert!(
        single_err.to_string().contains("exceeds limit 32"),
        "{single_err}"
    );

    let total_byte_cap = ArchiveLimits {
        max_entries: 100,
        max_total_bytes: 71,
        max_single_file_bytes: 64,
    };
    let total_err = verify_extracted_bundle_tree_with_limits(&stage, "Spark.app", total_byte_cap)
        .expect_err("cumulative total byte cap must trigger");
    assert!(
        total_err
            .to_string()
            .contains("exceeds maximum allowed 71 bytes"),
        "{total_err}"
    );

    let entry_count_cap = ArchiveLimits {
        max_entries: 3,
        max_total_bytes: 1024,
        max_single_file_bytes: 64,
    };
    let count_err = verify_extracted_bundle_tree_with_limits(&stage, "Spark.app", entry_count_cap)
        .expect_err("entry count cap must trigger");
    assert!(
        count_err
            .to_string()
            .contains("exceeds maximum allowed 3 entries"),
        "{count_err}"
    );

    let root = temp.path().join("ancestors");
    fs::create_dir_all(root.join("real")).expect("ancestors");
    assert!(ensure_no_symlink_ancestors(&root, Path::new("real/file.txt")).is_ok());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(temp.path(), root.join("linked")).expect("symlink dir");
        let sym_err = ensure_no_symlink_ancestors(&root, Path::new("linked/file.txt"))
            .expect_err("symlinked ancestor must fail");
        assert!(
            sym_err.to_string().contains("traverses existing symlink"),
            "{sym_err}"
        );
    }
}

#[cfg(target_os = "macos")]
fn encode_uncompressed_zstd_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 32);
    // RFC 8878 Zstandard magic + Frame_Header_Descriptor (Single_Segment=1, 4-byte FCS=0b10 -> 0xA0).
    out.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD, 0xA0]);
    let fcs = u32::try_from(payload.len()).expect("zstd test payload <= u32::MAX");
    out.extend_from_slice(&fcs.to_le_bytes());
    let chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![&[]]
    } else {
        payload.chunks(64 * 1024).collect()
    };
    for (idx, chunk) in chunks.iter().enumerate() {
        let last = u32::from(idx + 1 == chunks.len());
        let block_len = u32::try_from(chunk.len()).expect("chunk len");
        let header = last | (block_len << 3);
        out.extend_from_slice(&header.to_le_bytes()[..3]);
        out.extend_from_slice(chunk);
    }
    out
}

#[cfg(target_os = "macos")]
#[test]
fn macos_app_tar_zst_multi_frame_archive_installs_and_caches_baseline() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let work = TempTree::new();
    let stage = work.path().join("stage");
    let apps = work.path().join("Applications");
    let cache = work.path().join("cache");
    let app = stage.join("Spark.app");
    fs::create_dir_all(app.join("Contents/MacOS")).expect("macos");
    fs::create_dir_all(app.join("Contents/Resources")).expect("res");
    fs::create_dir_all(&apps).expect("apps");
    let plist = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
        <plist version=\"1.0\"><dict>\
        <key>CFBundleExecutable</key><string>spark</string>\
        <key>CFBundleIdentifier</key><string>dev.draki.spark.test</string>\
        <key>CFBundleName</key><string>Spark</string>\
        <key>CFBundlePackageType</key><string>APPL</string>\
        <key>CFBundleShortVersionString</key><string>0.8.1</string>\
        <key>CFBundleVersion</key><string>0.8.1</string>\
        </dict></plist>\n";
    fs::write(app.join("Contents/Info.plist"), plist).expect("plist");
    let bin = app.join("Contents/MacOS/spark");
    fs::write(&bin, fs::read("/usr/bin/true").expect("true")).expect("bin");
    fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).expect("chmod");
    fs::write(app.join("Contents/Resources/version.txt"), b"0.8.1-zst").expect("ver");

    let sign = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(&app)
        .status()
        .expect("codesign");
    assert!(sign.success());

    let plain_tar = work.path().join("spark.app.tar");
    let pack = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-cf")
        .arg(&plain_tar)
        .arg("-C")
        .arg(&stage)
        .arg("Spark.app")
        .status()
        .expect("tar -cf");
    assert!(pack.success());
    let tar_bytes = fs::read(&plain_tar).expect("read tar");
    let mid = tar_bytes.len() / 2;
    let mut multi_frame_zst = encode_uncompressed_zstd_frame(&tar_bytes[..mid]);
    multi_frame_zst.extend_from_slice(&encode_uncompressed_zstd_frame(&tar_bytes[mid..]));

    let target_app = apps.join("Spark.app");
    let installer = SparkPackageInstaller::dry_run(&cache).with_macos_target_app(&target_app);
    let url = format!("{DEFAULT_RELEASE_BASE_URL}/spark-macos-aarch64.app.tar.zst");
    installer
        .install_package(&sample_update(&url, "0.8.1"), &multi_frame_zst)
        .expect("install .app.tar.zst");

    assert_eq!(
        fs::read(target_app.join("Contents/Resources/version.txt")).expect("swapped version"),
        b"0.8.1-zst"
    );
    assert_eq!(installer.launches().len(), 1);
    assert_no_shell(&installer.launches()[0]);
}
