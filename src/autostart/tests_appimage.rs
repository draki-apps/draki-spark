use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::appimage::{resolve_autostart_exe_with, validate_linux_appimage_path};
#[cfg(unix)]
use super::{AutostartConfig, SPARK_AUTOSTART_APP_ID};

#[test]
fn linux_appimage_env_overrides_ephemeral_fuse_mount_path() {
    let appimage = OsStr::new("/opt/spark/Spark-0.3.1-x86_64.AppImage");
    let fuse_exe = PathBuf::from("/tmp/.mount_SparkAb12Cd/usr/bin/spark");

    let resolved = resolve_autostart_exe_with(
        true,
        Some(appimage),
        Ok(fuse_exe.clone()),
        Ok(PathBuf::from("/tmp")),
    )
    .expect("valid APPIMAGE must resolve on Linux");
    assert_eq!(
        resolved,
        Path::new("/opt/spark/Spark-0.3.1-x86_64.AppImage")
    );

    // Spaces inside directory names are allowed when path is absolute and control-char-free.
    let spaced = OsStr::new("/srv/Desktop Apps/Spark Launcher.AppImage");
    assert_eq!(
        validate_linux_appimage_path(spaced),
        Some(PathBuf::from("/srv/Desktop Apps/Spark Launcher.AppImage"))
    );

    // Non-Linux platforms must ignore APPIMAGE even if set in the process environment.
    let non_linux = resolve_autostart_exe_with(
        false,
        Some(appimage),
        Ok(fuse_exe.clone()),
        Ok(PathBuf::from("/tmp")),
    )
    .expect("non-Linux uses current_exe");
    assert_eq!(non_linux, fuse_exe);

    #[cfg(unix)]
    {
        let config = AutostartConfig::new(SPARK_AUTOSTART_APP_ID, &resolved)
            .expect("AutostartConfig accepts resolved AppImage path")
            .with_hidden(true);
        assert_eq!(
            config.app_path(),
            Path::new("/opt/spark/Spark-0.3.1-x86_64.AppImage")
        );
        assert_eq!(config.effective_args(), vec!["--hidden"]);
    }
}

#[test]
fn invalid_linux_appimage_values_fall_back_cleanly_to_current_exe() {
    let invalid_cases = [
        "",
        "   ",
        "Spark.AppImage",
        "./Spark.AppImage",
        "../Spark.AppImage",
        "/",
        "/opt/spark/",
        "/opt/spark/.",
        "/opt/spark/..",
        "/opt/spark/Spark.AppImage\n",
        "/opt/spark/Spark.AppImage\r",
        "/opt/spark/Spark\t.AppImage",
        "/opt/spark/Spark\0.AppImage",
        "/opt/spark/Spark\x1b[31m.AppImage",
        "/opt/spark/Spark\x7f.AppImage",
    ];

    let fallback_exe = PathBuf::from("/usr/bin/spark");
    for bad in invalid_cases {
        assert_eq!(
            validate_linux_appimage_path(OsStr::new(bad)),
            None,
            "expected invalid APPIMAGE {bad:?} to be rejected"
        );
        let resolved = resolve_autostart_exe_with(
            true,
            Some(OsStr::new(bad)),
            Ok(fallback_exe.clone()),
            Ok(PathBuf::from("/var/tmp")),
        )
        .expect("fallback to current_exe must succeed");
        assert_eq!(resolved, fallback_exe);
    }

    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let non_utf8 = OsString::from_vec(vec![b'/', b'o', b'p', b't', b'/', 0xff, 0xfe]);
        assert_eq!(validate_linux_appimage_path(&non_utf8), None);
        let resolved = resolve_autostart_exe_with(
            true,
            Some(&non_utf8),
            Ok(PathBuf::from("bin/spark")),
            Ok(PathBuf::from("/opt/spark")),
        )
        .expect("relative current_exe joins current_dir");
        assert_eq!(resolved, Path::new("/opt/spark/bin/spark"));
    }

    let missing_exe = resolve_autostart_exe_with(
        true,
        None,
        Err("unable to resolve current executable path"),
        Ok(PathBuf::from("/opt")),
    );
    assert_eq!(
        missing_exe,
        Err("unable to resolve current executable path".to_string())
    );
}
