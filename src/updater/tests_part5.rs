#[cfg(target_os = "macos")]
use std::fs;
use std::path::Path;

#[cfg(target_os = "macos")]
use draki_plugin_updater::UpdateInstaller;

#[cfg(target_os = "macos")]
use super::baseline::BaselineCache;
use super::macos_bundle::{
    MacosSigningRequirement, parse_designated_requirement, resolve_running_macos_app_bundle,
    validate_macos_app_archive_entries,
};
#[cfg(target_os = "macos")]
use super::package::SparkPackageInstaller;
use super::package::{PackageFormat, detect_package_format, plan_package_launch};
#[cfg(target_os = "macos")]
use super::tests_part1::TempTree;
use super::tests_part2::assert_no_shell;
#[cfg(target_os = "macos")]
use super::tests_part2::sample_update;
#[cfg(target_os = "macos")]
use super::transport::{DEFAULT_RELEASE_BASE_URL, current_manifest_platform};

#[test]
fn package_format_detection_supports_macos_app_targz_and_keeps_dmg_pkg_intact() {
    for (raw, os, expected) in [
        (
            "/tmp/spark-macos-aarch64.app.tar.gz",
            "macos",
            PackageFormat::MacosAppArchive,
        ),
        (
            "/tmp/Spark.APP.TGZ",
            "macos",
            PackageFormat::MacosAppArchive,
        ),
        (
            "/Applications/Spark.app",
            "macos",
            PackageFormat::MacosAppBundle,
        ),
        ("/tmp/Spark.dmg", "macos", PackageFormat::MacosDiskImage),
        ("/tmp/Spark.pkg", "macos", PackageFormat::MacosInstallerPkg),
        (
            r"C:\Temp\Spark_0.3.1_x86_64-setup.exe",
            "windows",
            PackageFormat::WindowsExe,
        ),
        (r"C:\Temp\SPARK.MSI", "windows", PackageFormat::WindowsMsi),
        (
            "/opt/spark-linux-x86_64.AppImage",
            "linux",
            PackageFormat::LinuxAppImage,
        ),
        (
            "/opt/spark_0.3.1_amd64.deb",
            "linux",
            PackageFormat::LinuxDeb,
        ),
        (
            "/opt/spark-0.3.1-1.x86_64.rpm",
            "linux",
            PackageFormat::LinuxRpm,
        ),
    ] {
        assert_eq!(
            detect_package_format(Path::new(raw), os).expect(raw),
            expected
        );
    }

    for (bad_path, os) in [
        ("", "macos"),
        ("/tmp/spark-macos.tar.gz", "macos"),
        ("/tmp/.app.tar.gz", "macos"),
        ("/tmp/.app.tgz", "macos"),
        ("/tmp/spark.app.tar.gz", "linux"),
        ("/tmp/spark.app.tar.gz", "windows"),
        ("/tmp/Spark.dmg", "freebsd"),
        (r"C:\Temp\Spark_0.3.1_x86_64.zip", "windows"),
        (r"C:\Temp\.exe", "windows"),
    ] {
        let err = detect_package_format(Path::new(bad_path), os).expect_err(bad_path);
        assert!(
            err.to_string().contains("unsupported installer package"),
            "({bad_path}, {os}) -> {err}"
        );
    }

    for target in [
        "/tmp/spark-macos-aarch64.app.tar.gz",
        "/Applications/Spark.app",
        "/tmp/Spark.dmg",
        "/tmp/Spark.pkg",
    ] {
        let plan = plan_package_launch(Path::new(target), "macos").expect(target);
        assert_eq!(plan.program, "/usr/bin/open");
        assert_eq!(plan.args, vec![target.to_owned()]);
        assert!(!plan.make_executable);
        assert_no_shell(&plan);
    }

    let dir = TempTree::new();
    let installer = SparkPackageInstaller::dry_run(dir.path());
    let raw_app_err = installer
        .install_package(
            &sample_update("https://updates.example/releases/Spark.app", "0.2.0"),
            b"not-a-flat-package",
        )
        .expect_err("raw .app URL must be rejected by install_package");
    assert!(
        raw_app_err
            .to_string()
            .contains("unsupported installer package"),
        "{raw_app_err}"
    );
    assert!(installer.launches().is_empty());
}

#[test]
fn macos_archive_entry_validator_rejects_traversal_and_malformed_bundles() {
    let valid = [
        "Spark.app/",
        "Spark.app/Contents/",
        "Spark.app/Contents/Info.plist",
        "Spark.app/Contents/MacOS/spark",
        "Spark.app/Contents/Resources/plugins/spark-plugin-ai/spark_plugin_ai.wasm",
    ];
    assert_eq!(
        validate_macos_app_archive_entries(valid).expect("valid bundle"),
        "Spark.app"
    );

    let rejected_cases: &[&[&str]] = &[
        &[],
        &["../Spark.app/Contents/Info.plist"],
        &[
            "Spark.app/../../etc/passwd",
            "Spark.app/Contents/Info.plist",
        ],
        &["./Spark.app/Contents/Info.plist"],
        &["/Applications/Spark.app/Contents/Info.plist"],
        &["Spark.app\\Contents\\Info.plist"],
        &["C:Spark.app/Contents/Info.plist"],
        &["Spark.app/Contents/Info.plist\0evil"],
        &[".Spark.app/Contents/Info.plist"],
        &["Spark.app/Contents/MacOS/spark"],
        &[
            "Spark.app/Contents/Info.plist",
            "Other.app/Contents/Info.plist",
        ],
        &["Spark.app/Contents/Info.plist", "README.md"],
    ];
    for entries in rejected_cases {
        assert!(
            validate_macos_app_archive_entries(entries.iter().copied()).is_err(),
            "expected archive entries {entries:?} to be rejected"
        );
    }
}

#[test]
fn running_bundle_and_designated_requirement_parsers_handle_all_modes() {
    assert_eq!(
        resolve_running_macos_app_bundle(Path::new("/Applications/Spark.app/Contents/MacOS/spark")),
        Some(Path::new("/Applications/Spark.app").to_path_buf())
    );
    assert_eq!(
        resolve_running_macos_app_bundle(Path::new("/tmp/target/release/spark")),
        None
    );

    assert_eq!(
        parse_designated_requirement("", "Spark.app: code object is not signed at all")
            .expect("unsigned"),
        MacosSigningRequirement::Unsigned
    );
    assert_eq!(
        parse_designated_requirement(
            "# designated => cdhash H\"0123456789abcdef0123456789abcdef01234567\"",
            ""
        )
        .expect("adhoc single"),
        MacosSigningRequirement::AdHoc
    );
    assert_eq!(
        parse_designated_requirement(
            "# designated => cdhash H\"0123456789abcdef\" or cdhash H\"fedcba9876543210\"",
            ""
        )
        .expect("adhoc universal"),
        MacosSigningRequirement::AdHoc
    );
    let cert_req = "identifier \"dev.draki.spark\" and anchor apple generic";
    assert_eq!(
        parse_designated_requirement(&format!("designated => {cert_req}"), "").expect("designated"),
        MacosSigningRequirement::Designated(cert_req.to_owned())
    );
    assert!(parse_designated_requirement("", "unrelated failure").is_err());
}

#[cfg(target_os = "macos")]
fn write_sample_macos_app(root: &Path, bundle_name: &str, binary_body: &[u8], sign_adhoc: bool) {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    let app_dir = root.join(bundle_name);
    let macos_dir = app_dir.join("Contents").join("MacOS");
    let res_dir = app_dir.join("Contents").join("Resources");
    fs::create_dir_all(&macos_dir).expect("create MacOS");
    fs::create_dir_all(&res_dir).expect("create Resources");
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
<key>CFBundleExecutable</key>
<string>spark</string>
<key>CFBundleIdentifier</key>
<string>dev.draki.spark.test</string>
<key>CFBundleName</key>
<string>Spark</string>
<key>CFBundlePackageType</key>
<string>APPL</string>
<key>CFBundleShortVersionString</key>
<string>0.2.0</string>
<key>CFBundleVersion</key>
<string>0.2.0</string>
</dict>
</plist>
"#;
    fs::write(app_dir.join("Contents").join("Info.plist"), plist).expect("write plist");
    let bin_path = macos_dir.join("spark");
    fs::write(&bin_path, binary_body).expect("write binary");
    fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755)).expect("chmod binary");
    fs::write(res_dir.join("payload.txt"), binary_body).expect("write resource");
    std::os::unix::fs::symlink("payload.txt", res_dir.join("payload-link.txt"))
        .expect("internal relative symlink");
    if !sign_adhoc {
        return;
    }
    let status = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(&app_dir)
        .status()
        .expect("codesign");
    assert!(status.success(), "ad-hoc codesign must succeed");
}

#[cfg(target_os = "macos")]
#[test]
fn macos_app_targz_swaps_signed_bundle_atomically_and_rejects_symlink_escape() {
    use std::process::Command;

    let work = TempTree::new();
    let apps_dir = work.path().join("Applications");
    let build_v1 = work.path().join("build-v1");
    let build_v2 = work.path().join("build-v2");
    let cache_dir = work.path().join("cache");
    fs::create_dir_all(&apps_dir).expect("apps dir");

    let macho_seed = fs::read("/usr/bin/true").expect("read /usr/bin/true");
    write_sample_macos_app(&build_v1, "Spark.app", &macho_seed, true);
    let target_app = apps_dir.join("Spark.app");
    fs::rename(build_v1.join("Spark.app"), &target_app).expect("place v1 app");
    fs::write(
        target_app
            .join("Contents")
            .join("Resources")
            .join("version.txt"),
        b"0.1.0",
    )
    .expect("stamp v1");
    let resign_v1 = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(&target_app)
        .status()
        .expect("resign v1");
    assert!(resign_v1.success());

    write_sample_macos_app(&build_v2, "Spark.app", &macho_seed, false);
    fs::write(
        build_v2
            .join("Spark.app")
            .join("Contents")
            .join("Resources")
            .join("version.txt"),
        b"0.2.0",
    )
    .expect("stamp v2");
    let sign_v2 = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "--sign", "-"])
        .arg(build_v2.join("Spark.app"))
        .status()
        .expect("sign v2");
    assert!(sign_v2.success());

    let archive_path = work.path().join("spark-macos-aarch64.app.tar.gz");
    let pack = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .args(["-czf"])
        .arg(&archive_path)
        .arg("-C")
        .arg(&build_v2)
        .arg("Spark.app")
        .status()
        .expect("pack app.tar.gz");
    assert!(pack.success());
    let archive_bytes = fs::read(&archive_path).expect("read archive");

    let installer = SparkPackageInstaller::dry_run(&cache_dir).with_macos_target_app(&target_app);
    let url = format!("{DEFAULT_RELEASE_BASE_URL}/spark-macos-aarch64.app.tar.gz");
    installer
        .install_package(&sample_update(&url, "0.2.0"), &archive_bytes)
        .expect("install .app.tar.gz");

    assert_eq!(
        fs::read(
            target_app
                .join("Contents")
                .join("Resources")
                .join("version.txt")
        )
        .expect("version.txt"),
        b"0.2.0"
    );
    let verify = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&target_app)
        .status()
        .expect("verify swapped app");
    assert!(verify.success(), "swapped Spark.app must pass codesign");

    let baseline = BaselineCache::new(&cache_dir);
    assert_eq!(
        baseline
            .load_matching("0.2.0", current_manifest_platform())
            .as_deref(),
        Some(archive_bytes.as_slice())
    );
    assert_eq!(installer.launches().len(), 1);
    assert_eq!(installer.launches()[0].program, "/usr/bin/open");
    assert_no_shell(&installer.launches()[0]);

    let bad_build = work.path().join("build-bad");
    write_sample_macos_app(&bad_build, "Spark.app", &macho_seed, false);
    std::os::unix::fs::symlink(
        "../../../outside-secret",
        bad_build
            .join("Spark.app")
            .join("Contents")
            .join("Resources")
            .join("escape"),
    )
    .expect("escape symlink");
    let bad_archive = work.path().join("bad.app.tar.gz");
    let bad_pack = Command::new("/usr/bin/tar")
        .env("COPYFILE_DISABLE", "1")
        .args(["-czf"])
        .arg(&bad_archive)
        .arg("-C")
        .arg(&bad_build)
        .arg("Spark.app")
        .status()
        .expect("pack bad");
    assert!(bad_pack.success());
    let bad_bytes = fs::read(&bad_archive).expect("read bad");
    let err = installer
        .install_package(&sample_update(&url, "0.3.0"), &bad_bytes)
        .expect_err("escaping symlink must be rejected");
    assert!(err.to_string().contains("symlink"), "{err}");
    assert_eq!(
        fs::read(
            target_app
                .join("Contents")
                .join("Resources")
                .join("version.txt")
        )
        .expect("v2 preserved"),
        b"0.2.0"
    );
}
