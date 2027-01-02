#[cfg(unix)]
use super::sandbox;
#[cfg(unix)]
use crate::{fs_read_bytes, fs_stat, fs_write_bytes};

#[cfg(unix)]
#[test]
fn dangling_symlinks_and_loops_cannot_escape_scope_or_crash_list_dir() {
    use crate::fs_list_dir;

    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let root = dir.path().join("allowed");
    std::fs::create_dir_all(&root).unwrap();

    std::os::unix::fs::symlink(
        outside.path().join("missing-secret.txt"),
        root.join("esc_file"),
    )
    .unwrap();
    std::os::unix::fs::symlink(outside.path().join("new_outside_dir"), root.join("esc_dir"))
        .unwrap();
    std::os::unix::fs::symlink(root.join("future.txt"), root.join("in_dangling")).unwrap();
    std::os::unix::fs::symlink(root.join("loop_b"), root.join("loop_a")).unwrap();
    std::os::unix::fs::symlink(root.join("loop_a"), root.join("loop_b")).unwrap();
    std::fs::write(root.join("ok.txt"), b"ok").unwrap();

    let mut scope = sandbox(dir.path());
    scope.allowed_paths.push(root.display().to_string());

    for bad in [
        root.join("esc_file"),
        root.join("esc_dir").join("pwned.txt"),
    ] {
        let stat_err = fs_stat(&scope, &bad).unwrap_err();
        assert!(
            stat_err.to_string().contains("outside the allowed scope"),
            "{bad:?}: {stat_err}"
        );
        let write_err = fs_write_bytes(&scope, &bad, b"x", false).unwrap_err();
        assert!(
            write_err.to_string().contains("outside the allowed scope"),
            "{bad:?}: {write_err}"
        );
    }
    assert!(!outside.path().join("new_outside_dir").exists());

    let in_stat = fs_stat(&scope, root.join("in_dangling")).unwrap();
    assert!(!in_stat.exists);
    let dangling_err = fs_read_bytes(&scope, root.join("in_dangling"), 16).unwrap_err();
    assert!(
        dangling_err.to_string().contains("path does not exist"),
        "{dangling_err}"
    );

    let loop_err = fs_stat(&scope, root.join("loop_a")).unwrap_err();
    let loop_msg = loop_err.to_string();
    assert!(
        loop_msg.contains("too many symlink levels") || loop_msg.contains("canonicalize"),
        "unexpected symlink loop error: {loop_msg}"
    );

    let entries = fs_list_dir(&scope, &root, 20).unwrap();
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"ok.txt"));
    assert!(names.contains(&"in_dangling"));
    assert!(!names.contains(&"esc_file"));
    assert!(!names.contains(&"esc_dir"));
    assert!(!names.contains(&"loop_a"));
}

#[test]
fn cross_os_windows_verbatim_case_insensitivity_and_credential_aliases() {
    use crate::pathutil::{
        has_ntfs_stream_colon, is_credential_name, windows_path_eq, windows_path_starts_with,
    };

    assert!(windows_path_starts_with(
        r"\\?\C:\Profiles\Alice\AppData\Local\Spark\Cache\item.json",
        r"c:\profiles\alice\appdata\local\spark\cache"
    ));
    assert!(windows_path_starts_with(
        r"D:/Work/Project/sub/file.rs",
        r"\\?\d:\WORK\project."
    ));
    assert!(!windows_path_starts_with(
        r"C:\Work\Project-Other\file.rs",
        r"C:\Work\Project"
    ));
    assert!(!windows_path_starts_with(
        r"\\server\share\file.txt",
        r"\\server\share"
    ));
    assert!(!windows_path_starts_with(
        r"\\?\UNC\server\share\file.txt",
        r"C:\"
    ));
    assert!(!windows_path_starts_with(
        r"C:\Config\kv.json::$DATA",
        r"C:\Config"
    ));
    assert!(windows_path_eq(
        r"\\?\c:\Cfg\webdav.json",
        r"C:\cfg\WEBDAV.JSON."
    ));
    assert!(has_ntfs_stream_colon("kv.json::$DATA"));

    for blocked in [
        "kv.json",
        "KV.JSON",
        "kv.json.",
        "kv.json ",
        "kv.json::$DATA",
        "webdav.json",
        "WebDav.json..",
        "webdav.json:secret",
    ] {
        assert!(is_credential_name(blocked), "expected blocked: {blocked}");
    }
    assert!(!is_credential_name("settings.json"));
}
