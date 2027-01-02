use std::ffi::OsStr;
use std::path::Path;
use std::sync::Arc;

use draki_plugin_autostart::{AutostartBackend, AutostartConfig};
use draki_runtime::mock_io::{MockIoHub, install_scoped};

use super::SPARK_AUTOSTART_APP_ID;
use super::backend::{SparkDesktopAutostartBackend, atomic_write_file};
use super::platforms::{
    build_macos_launch_agent_plist, build_xdg_desktop_entry, format_windows_run_command,
    normalize_windows_exe_path, parse_xdg_desktop_enabled, quote_xdg_exec_arg,
    resolve_xdg_autostart_dir_with, validate_macos_autostart_path,
};

#[test]
fn linux_xdg_desktop_quoting_escaping_and_gnome_enabled_state_parsing() {
    assert_eq!(
        resolve_xdg_autostart_dir_with(
            Some(OsStr::new("/var/lib/xdg-config")),
            Some(Path::new("/opt/fallback")),
        ),
        Ok(Path::new("/var/lib/xdg-config/autostart").to_path_buf()),
    );
    // Relative, traversal, or control-char XDG_CONFIG_HOME falls back to $HOME/.config/autostart.
    for bad_xdg in ["relative/cfg", "/var/../etc", "/var/cfg\n", "   "] {
        assert_eq!(
            resolve_xdg_autostart_dir_with(Some(OsStr::new(bad_xdg)), Some(Path::new("/srv/acct")),),
            Ok(Path::new("/srv/acct/.config/autostart").to_path_buf()),
        );
    }

    assert_eq!(quote_xdg_exec_arg("--hidden"), Ok("--hidden".to_string()));
    assert_eq!(quote_xdg_exec_arg("%f"), Ok("%%f".to_string()));
    assert_eq!(quote_xdg_exec_arg(""), Ok("\"\"".to_string()));
    assert_eq!(
        quote_xdg_exec_arg("--profile=work"),
        Ok("\"--profile=work\"".to_string()),
    );
    assert_eq!(
        quote_xdg_exec_arg("/opt/My Apps/Spark (Beta) 100%/spark"),
        Ok("\"/opt/My Apps/Spark (Beta) 100%%/spark\"".to_string()),
    );
    assert_eq!(
        quote_xdg_exec_arg(r#"a"b\c$d`e"#),
        Ok(r#""a\\"b\\\\c\\$d\\`e""#.to_string()),
    );
    assert!(quote_xdg_exec_arg("--bad\nExec=evil").is_err());
    assert!(quote_xdg_exec_arg("--bad\0arg").is_err());

    let entry = build_xdg_desktop_entry(
        SPARK_AUTOSTART_APP_ID,
        Path::new("/opt/Spark Apps/Spark $1.AppImage"),
        &["--hidden".to_string()],
    )
    .expect("valid XDG desktop entry");
    assert!(entry.contains("Exec=\"/opt/Spark Apps/Spark \\\\$1.AppImage\" --hidden\n"));
    assert!(entry.contains("X-GNOME-Autostart-enabled=true\n"));
    assert!(parse_xdg_desktop_enabled(&entry));

    // GNOME Startup Applications / KDE disable flags must report disabled.
    let gnome_disabled = entry.replace(
        "X-GNOME-Autostart-enabled=true",
        "X-GNOME-Autostart-enabled=false",
    );
    assert!(!parse_xdg_desktop_enabled(&gnome_disabled));
    let hidden_disabled = entry.replace("Hidden=false", "Hidden=true");
    assert!(!parse_xdg_desktop_enabled(&hidden_disabled));
    assert!(!parse_xdg_desktop_enabled("# comment only\n"));
}

#[test]
fn macos_launch_agent_plist_escaping_translocation_guard_and_plutil_lint() {
    assert!(
        validate_macos_autostart_path(Path::new("/Applications/Spark.app/Contents/MacOS/spark"))
            .is_ok()
    );
    let translocated = validate_macos_autostart_path(Path::new(
        "/private/var/folders/ab/cd/T/AppTranslocation/1234/d/Spark.app/Contents/MacOS/spark",
    ))
    .expect_err("Gatekeeper AppTranslocation path must be rejected");
    assert!(translocated.contains("Gatekeeper translocation"));

    let dmg_mount = validate_macos_autostart_path(Path::new(
        "/Volumes/Spark 0.3.1/Spark.app/Contents/MacOS/spark",
    ))
    .expect_err("mounted DMG path must be rejected");
    assert!(dmg_mount.contains("mounted disk image"));

    let xml = build_macos_launch_agent_plist(
        SPARK_AUTOSTART_APP_ID,
        SPARK_AUTOSTART_APP_ID,
        Path::new("/Applications/Spark & Tools <Dev>.app/Contents/MacOS/spark"),
        &["--hidden".to_string(), "--tag='a\"b'".to_string()],
    )
    .expect("valid macOS LaunchAgent plist");
    assert!(xml.contains("<key>AssociatedBundleIdentifiers</key>"));
    assert!(xml.contains("<string>dev.draki.spark</string>"));
    assert!(xml.contains(
        "<string>/Applications/Spark &amp; Tools &lt;Dev&gt;.app/Contents/MacOS/spark</string>"
    ));
    assert!(xml.contains("<string>--tag=&apos;a&quot;b&apos;</string>"));
    assert!(
        build_macos_launch_agent_plist(
            SPARK_AUTOSTART_APP_ID,
            SPARK_AUTOSTART_APP_ID,
            Path::new("/Applications/Spark.app/Contents/MacOS/spark"),
            &["--bad\x07bell".to_string()],
        )
        .is_err()
    );

    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut child = Command::new("/usr/bin/plutil")
            .args(["-lint", "-s", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn plutil");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(xml.as_bytes())
            .expect("write plist xml");
        let out = child.wait_with_output().expect("wait plutil");
        assert!(
            out.status.success(),
            "plutil rejected LaunchAgent XML: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn windows_registry_path_normalization_quoting_and_atomic_write_roundtrip() {
    assert_eq!(
        normalize_windows_exe_path(r"\\?\C:\Program Files\Spark\spark.exe"),
        Ok(r"C:\Program Files\Spark\spark.exe".to_string()),
    );
    assert_eq!(
        normalize_windows_exe_path(r"\\?\UNC\fileserver\Apps Share\Spark\spark.exe"),
        Ok(r"\\fileserver\Apps Share\Spark\spark.exe".to_string()),
    );
    assert_eq!(
        normalize_windows_exe_path(r#""C:\Program Files\Spark\spark.exe""#),
        Ok(r"C:\Program Files\Spark\spark.exe".to_string()),
    );
    for bad_win in [
        "",
        "spark.exe",
        r"relative\spark.exe",
        r#"C:\Program "Files"\spark.exe"#,
        "C:\\Program Files\\spark.exe\0",
        "C:\\Program Files\\spark.exe\n",
        r"\\server_only\share_only",
        r"C:\trailing\",
    ] {
        assert!(
            normalize_windows_exe_path(bad_win).is_err(),
            "expected invalid Windows path {bad_win:?} to fail"
        );
    }

    assert_eq!(
        format_windows_run_command(
            r"\\?\C:\Program Files\Spark Launcher\spark.exe",
            &[
                "--hidden".to_string(),
                r#"C:\Data Dir\"#.to_string(),
                r#"a\"b"#.to_string(),
                String::new(),
            ],
        ),
        Ok(
            r#""C:\Program Files\Spark Launcher\spark.exe" --hidden "C:\Data Dir\\" "a\\\"b" """#
                .to_string()
        ),
    );

    // Verify atomic_write_file replaces files cleanly and leaves zero temp siblings behind.
    let dir = std::env::temp_dir().join(format!("spark-autostart-atomic-{}", std::process::id()));
    let target = dir.join("nested").join("dev.draki.spark.desktop");
    atomic_write_file(&target, "v1\n").expect("atomic write v1");
    assert_eq!(std::fs::read_to_string(&target).expect("read v1"), "v1\n");
    atomic_write_file(&target, "v2-updated\n").expect("atomic write v2");
    assert_eq!(
        std::fs::read_to_string(&target).expect("read v2"),
        "v2-updated\n"
    );
    let siblings: Vec<_> = std::fs::read_dir(target.parent().expect("parent"))
        .expect("read_dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(siblings, vec!["dev.draki.spark.desktop"]);
    let _ = std::fs::remove_dir_all(&dir);

    // Verify SparkDesktopAutostartBackend honors MockIoHub hermetically.
    let hub = Arc::new(MockIoHub::new());
    let _guard = install_scoped(Arc::clone(&hub));
    let backend = SparkDesktopAutostartBackend;
    #[cfg(windows)]
    let exe = r"C:\Program Files\Spark\spark.exe";
    #[cfg(not(windows))]
    let exe = "/Applications/Spark.app/Contents/MacOS/spark";
    let cfg = AutostartConfig::new(SPARK_AUTOSTART_APP_ID, exe)
        .expect("cfg")
        .with_hidden(true);
    assert!(!backend.is_enabled(&cfg).expect("initial"));
    backend.enable(&cfg).expect("enable mock");
    assert!(backend.is_enabled(&cfg).expect("enabled"));
    backend.disable(&cfg).expect("disable mock");
    assert!(!backend.is_enabled(&cfg).expect("disabled"));
}
