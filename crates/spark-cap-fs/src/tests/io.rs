use super::sandbox;
use crate::{
    MAX_CHUNK_BYTES, fs_list_dir, fs_read_bytes, fs_read_chunk, fs_stat, fs_write_bytes, to_json,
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
    let names: Vec<_> = fs_list_dir(&scope, &scope.config_dir, 10)
        .unwrap()
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(names.contains(&"settings.json".to_owned()));
    assert!(!names.iter().any(|name| name == "webdav.json"));
}
