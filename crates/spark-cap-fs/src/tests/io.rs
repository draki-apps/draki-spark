use super::sandbox;
use crate::io::{atomic_tmp_name, write_tmp};
use crate::{
    MAX_CHUNK_BYTES, fs_authorize_write, fs_list_dir, fs_read_bytes, fs_read_chunk, fs_stat,
    fs_write_bytes, to_json,
};

#[test]
fn stat_list_chunk_and_atomic_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut scope = sandbox(dir.path());
    let root = dir.path().join("work");
    std::fs::create_dir_all(&root).unwrap();
    scope.allowed_paths.push(root.display().to_string());

    let missing = fs_stat(&scope, root.join("new.txt")).unwrap();
    assert!(!missing.exists);
    assert!(to_json(&missing).unwrap().contains("\"exists\":false"));

    let target = root.join("data.bin");
    fs_write_bytes(&scope, &target, b"abcdefghij", true).unwrap();
    assert!(!target.with_extension("bin.tmp").exists());
    assert!(!root.join("data.bin.tmp").exists());
    let stat = fs_stat(&scope, &target).unwrap();
    assert!(stat.exists && stat.is_file && !stat.is_dir);
    assert_eq!(stat.size, 10);
    assert!(stat.modified_ms.is_some());
    assert_eq!(fs_read_bytes(&scope, &target, 100).unwrap(), b"abcdefghij");
    assert_eq!(fs_read_chunk(&scope, &target, 2, 4).unwrap(), b"cdef");
    assert!(fs_read_chunk(&scope, &target, 0, MAX_CHUNK_BYTES + 1).is_err());
    assert!(fs_read_chunk(&scope, &target, 50, 4).unwrap().is_empty());
    assert!(fs_read_bytes(&scope, &target, 4).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&target).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    std::fs::write(root.join("b.txt"), b"b").unwrap();
    std::fs::create_dir(root.join("sub")).unwrap();
    let listed = fs_list_dir(&scope, &root, 10).unwrap();
    let names: Vec<_> = listed.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"data.bin"));
    assert!(names.contains(&"b.txt"));
    assert!(names.contains(&"sub"));
    assert_eq!(fs_list_dir(&scope, &root, 0).unwrap().len(), 0);

    scope.allowed_paths = vec!["$CONFIG".into()];
    std::fs::write(scope.config_dir.join("settings.json"), b"{}").unwrap();
    std::fs::write(scope.config_dir.join("webdav.json"), b"secret").unwrap();
    assert!(fs_authorize_write(&scope, scope.config_dir.join("settings.json")).is_ok());
    assert!(fs_authorize_write(&scope, scope.config_dir.join("webdav.json")).is_err());
    let names: Vec<_> = fs_list_dir(&scope, &scope.config_dir, 10)
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(names.contains(&"settings.json".to_owned()));
    assert!(!names.iter().any(|name| name == "webdav.json"));

    struct MediaProbeCleanup {
        file: std::path::PathBuf,
        dir: std::path::PathBuf,
    }
    impl Drop for MediaProbeCleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.file);
            let _ = std::fs::remove_dir(&self.dir);
        }
    }

    // $MEDIA_CAPTURE authorizes only the process-scoped capture dir, never arbitrary temp files.
    scope.allowed_paths = vec!["$MEDIA_CAPTURE".into()];
    let media_dir = crate::scope::media_capture_dir();
    let probe = media_dir.join("unit-probe-io.png");
    let _cleanup = MediaProbeCleanup {
        file: probe.clone(),
        dir: media_dir,
    };
    fs_write_bytes(&scope, &probe, b"\x89PNG\r\n\x1a\npayload", true).unwrap();
    assert_eq!(
        fs_read_bytes(&scope, &probe, 64).unwrap(),
        b"\x89PNG\r\n\x1a\npayload"
    );
    let cap_err = fs_read_bytes(&scope, &probe, 4).unwrap_err();
    assert!(
        cap_err.to_string().contains("exceeds 4 byte read cap"),
        "{cap_err}"
    );
    let outside_err = fs_stat(&scope, std::env::temp_dir().join("outside-temp.png")).unwrap_err();
    assert!(
        outside_err
            .to_string()
            .contains("outside the allowed scope"),
        "{outside_err}"
    );
}

#[test]
fn atomic_tmp_uses_unique_suffix_and_refuses_preexisting_or_symlink_targets() {
    let first = atomic_tmp_name(std::ffi::OsStr::new("notes.txt"));
    let second = atomic_tmp_name(std::ffi::OsStr::new("notes.txt"));
    assert_ne!(first, second);
    let first_str = first.to_string_lossy();
    assert!(first_str.starts_with(".notes.txt."));
    assert!(first_str.ends_with(".tmp"));

    let dir = tempfile::tempdir().unwrap();
    let colliding = dir.path().join(".notes.txt.collision.tmp");
    std::fs::write(&colliding, b"existing").unwrap();
    assert!(write_tmp(&colliding, b"overwrite", true).is_err());
    assert_eq!(std::fs::read(&colliding).unwrap(), b"existing");

    #[cfg(unix)]
    {
        let victim = dir.path().join("victim.txt");
        std::fs::write(&victim, b"intact").unwrap();
        let link = dir.path().join(".notes.txt.symlink.tmp");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert!(write_tmp(&link, b"hijack", true).is_err());
        assert_eq!(std::fs::read(&victim).unwrap(), b"intact");
    }
}
