use super::sandbox;
use crate::{fs_read_bytes, fs_stat, fs_write_bytes};

#[test]
fn rejects_parent_dir_and_nul() {
    let dir = tempfile::tempdir().unwrap();
    let mut scope = sandbox(dir.path());
    scope.allowed_paths.push(dir.path().display().to_string());
    let escaped = dir.path().join("..").join("secret");
    let err = fs_stat(&scope, &escaped).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");

    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        use std::path::PathBuf;
        let raw = dir.path().as_os_str().as_bytes();
        let mut bytes = raw.to_vec();
        bytes.extend_from_slice(b"/a\0b");
        let path = PathBuf::from(OsStr::from_bytes(&bytes));
        let err = fs_stat(&scope, &path).unwrap_err();
        assert!(err.to_string().contains("NUL"), "{err}");
    }
}

#[cfg(unix)]
#[test]
fn symlink_cannot_escape_allowed_root() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret");
    std::fs::write(&secret, b"nope").unwrap();
    let root = dir.path().join("allowed");
    std::fs::create_dir_all(&root).unwrap();
    std::os::unix::fs::symlink(&secret, root.join("link")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("dirlink")).unwrap();
    let mut scope = sandbox(dir.path());
    scope.allowed_paths.push(root.display().to_string());

    let err = fs_read_bytes(&scope, root.join("link"), 64).unwrap_err();
    assert!(
        err.to_string().contains("outside the allowed scope"),
        "{err}"
    );
    let err = fs_read_bytes(&scope, root.join("dirlink").join("secret"), 64).unwrap_err();
    assert!(
        err.to_string().contains("outside the allowed scope"),
        "{err}"
    );
    let err = fs_write_bytes(&scope, root.join("dirlink").join("owned"), b"x", false).unwrap_err();
    assert!(
        err.to_string().contains("outside the allowed scope"),
        "{err}"
    );

    std::fs::write(root.join("inside"), b"yes").unwrap();
    std::os::unix::fs::symlink(root.join("inside"), root.join("ok-link")).unwrap();
    let bytes = fs_read_bytes(&scope, root.join("ok-link"), 64).unwrap();
    assert_eq!(bytes, b"yes");
}

#[test]
fn active_context_config_cache_desktop_and_home() {
    let dir = tempfile::tempdir().unwrap();
    let mut scope = sandbox(dir.path());
    let active = dir.path().join("active");
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&active).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    let open = elsewhere.join("open.txt");
    let sibling = elsewhere.join("sibling.txt");
    std::fs::write(&open, b"open").unwrap();
    std::fs::write(&sibling, b"ungranted").unwrap();
    std::fs::write(active.join("note.txt"), b"note").unwrap();
    std::fs::write(scope.config_dir.join("settings.json"), b"cfg").unwrap();
    std::fs::write(scope.config_dir.join("webdav.json"), b"secret").unwrap();
    std::fs::write(scope.config_dir.join("kv.json"), b"secret").unwrap();
    std::fs::create_dir_all(scope.config_dir.join("profiles")).unwrap();
    std::fs::write(scope.config_dir.join("profiles/a.json"), b"profile").unwrap();
    std::fs::write(scope.cache_dir.join("blob"), b"cache").unwrap();
    let desktop = scope.desktop_dir.clone().unwrap();
    std::fs::write(desktop.join("screen"), b"desk").unwrap();
    let home = scope.home_dir.clone().unwrap();
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/config"), b"ssh").unwrap();
    std::fs::write(home.join(".bashrc"), b"no").unwrap();

    scope.allowed_paths = vec!["$ACTIVE_CONTEXT".into()];
    scope.active_dir = Some(active.clone());
    scope.active_files = vec![open.clone()];
    assert_eq!(
        fs_read_bytes(&scope, active.join("note.txt"), 16).unwrap(),
        b"note"
    );
    assert_eq!(fs_read_bytes(&scope, &open, 16).unwrap(), b"open");
    let sibling_err = fs_read_bytes(&scope, &sibling, 16).unwrap_err();
    assert!(
        sibling_err
            .to_string()
            .contains("outside the allowed scope"),
        "expected scope rejection for existing sibling, got: {sibling_err}"
    );

    scope.allowed_paths = vec!["$CONFIG".into()];
    assert_eq!(
        fs_read_bytes(&scope, scope.config_dir.join("settings.json"), 16).unwrap(),
        b"cfg"
    );
    let err = fs_read_bytes(&scope, scope.config_dir.join("webdav.json"), 16).unwrap_err();
    assert!(err.to_string().contains("credential file blocked"), "{err}");
    let err = fs_read_bytes(&scope, scope.config_dir.join("kv.json"), 16).unwrap_err();
    assert!(err.to_string().contains("credential file blocked"), "{err}");

    scope.allowed_paths = vec!["$CONFIG/profiles".into()];
    assert_eq!(
        fs_read_bytes(&scope, scope.config_dir.join("profiles/a.json"), 16).unwrap(),
        b"profile"
    );
    assert!(fs_read_bytes(&scope, scope.config_dir.join("settings.json"), 16).is_err());

    scope.allowed_paths = vec!["$CONFIG/webdav.json".into()];
    assert_eq!(
        fs_read_bytes(&scope, scope.config_dir.join("webdav.json"), 16).unwrap(),
        b"secret"
    );
    for denied in ["kv.json", "settings.json"] {
        let err = fs_read_bytes(&scope, scope.config_dir.join(denied), 16).unwrap_err();
        assert!(
            err.to_string().contains("outside the allowed scope"),
            "{denied}: expected exact-grant scope rejection, got `{err}`"
        );
    }

    scope.allowed_paths = vec!["$CACHE".into()];
    assert_eq!(
        fs_read_bytes(&scope, scope.cache_dir.join("blob"), 16).unwrap(),
        b"cache"
    );
    assert!(fs_read_bytes(&scope, scope.config_dir.join("settings.json"), 16).is_err());

    scope.allowed_paths = vec!["$DESKTOP".into()];
    assert_eq!(
        fs_read_bytes(&scope, desktop.join("screen"), 16).unwrap(),
        b"desk"
    );

    scope.allowed_paths = vec!["~/.ssh".into()];
    assert_eq!(
        fs_read_bytes(&scope, home.join(".ssh/config"), 16).unwrap(),
        b"ssh"
    );
    assert!(fs_read_bytes(&scope, home.join(".bashrc"), 16).is_err());

    scope.allowed_paths = vec!["$CONFIG/../../etc".into()];
    let err = fs_stat(&scope, scope.config_dir.join("settings.json")).unwrap_err();
    assert!(err.to_string().contains("path traversal"), "{err}");
}

#[test]
fn allows_only_standard_windows_disk_prefixes() {
    use std::ffi::OsStr;
    use std::path::{Path, Prefix};

    use crate::pathutil::{is_allowed_disk_prefix, lexical_absolute};

    assert!(is_allowed_disk_prefix(Prefix::Disk(b'C')));
    assert!(is_allowed_disk_prefix(Prefix::VerbatimDisk(b'D')));
    assert!(!is_allowed_disk_prefix(Prefix::UNC(
        OsStr::new("server"),
        OsStr::new("share"),
    )));
    assert!(!is_allowed_disk_prefix(Prefix::VerbatimUNC(
        OsStr::new("server"),
        OsStr::new("share"),
    )));
    assert!(!is_allowed_disk_prefix(Prefix::DeviceNS(OsStr::new(
        "COM1"
    ))));
    assert!(!is_allowed_disk_prefix(Prefix::Verbatim(OsStr::new(
        "Volume{1}"
    ))));

    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join(".").join("sub").join("file.txt");
    let normalized = lexical_absolute(&nested).unwrap();
    assert_eq!(normalized, dir.path().join("sub").join("file.txt"));
    assert!(lexical_absolute(Path::new("relative/file.txt")).is_err());
    assert!(lexical_absolute(&dir.path().join("..").join("escape")).is_err());
}

#[test]
fn missing_desktop_or_home_dir_does_not_block_cache_or_config_grants() {
    let dir = tempfile::tempdir().unwrap();
    let mut scope = sandbox(dir.path());
    let desktop = scope.desktop_dir.take().unwrap();
    let home = scope.home_dir.take().unwrap();
    std::fs::write(scope.config_dir.join("settings.json"), b"cfg").unwrap();
    std::fs::write(scope.config_dir.join("webdav.json"), b"secret").unwrap();
    std::fs::write(desktop.join("screen"), b"desk").unwrap();
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/config"), b"ssh").unwrap();

    scope.allowed_paths = vec![
        "$CACHE".into(),
        "$CONFIG".into(),
        "$DESKTOP".into(),
        "~".into(),
        "~/".into(),
        "~/.ssh".into(),
    ];
    let qr_png = scope.cache_dir.join("spark/qr/test.png");
    fs_write_bytes(&scope, &qr_png, b"png-bytes", false).unwrap();
    assert_eq!(fs_read_bytes(&scope, &qr_png, 32).unwrap(), b"png-bytes");
    assert_eq!(
        fs_read_bytes(&scope, scope.config_dir.join("settings.json"), 16).unwrap(),
        b"cfg"
    );
    let cred_err = fs_read_bytes(&scope, scope.config_dir.join("webdav.json"), 16).unwrap_err();
    assert!(
        cred_err.to_string().contains("credential file blocked"),
        "{cred_err}"
    );
    for denied in [
        dir.path().join("outside.txt"),
        desktop.join("screen"),
        home.join(".ssh/config"),
    ] {
        let err = fs_write_bytes(&scope, &denied, b"nope", false).unwrap_err();
        assert!(
            err.to_string().contains("outside the allowed scope"),
            "{err}"
        );
    }

    scope.allowed_paths = vec!["$DESKTOP".into(), "~".into(), "~/".into(), "~/.ssh".into()];
    let err = fs_read_bytes(&scope, &qr_png, 32).unwrap_err();
    assert!(
        err.to_string().contains("outside the allowed scope"),
        "{err}"
    );

    scope.home_dir = Some(home.clone());
    assert_eq!(
        fs_read_bytes(&scope, home.join(".ssh/config"), 16).unwrap(),
        b"ssh"
    );
    assert!(
        fs_read_bytes(&scope, desktop.join("screen"), 16)
            .unwrap_err()
            .to_string()
            .contains("outside the allowed scope")
    );

    scope.home_dir = None;
    scope.desktop_dir = Some(desktop.clone());
    assert_eq!(
        fs_read_bytes(&scope, desktop.join("screen"), 16).unwrap(),
        b"desk"
    );
    assert!(
        fs_read_bytes(&scope, home.join(".ssh/config"), 16)
            .unwrap_err()
            .to_string()
            .contains("outside the allowed scope")
    );
}
