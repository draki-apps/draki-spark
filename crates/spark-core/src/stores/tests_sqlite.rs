use super::io::corrupt_backup_path;
use super::*;

#[test]
fn wal_mode_busy_timeout_write_through_latch_and_reopen_persistence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("frecency.sqlite");

    let store = SqliteFrecencyStore::open(&db_path).expect("open WAL sqlite store");
    assert_eq!(store.journal_mode().expect("journal_mode"), "wal");
    assert_eq!(
        store.busy_timeout_ms().expect("busy_timeout"),
        i64::try_from(DEFAULT_SQLITE_BUSY_TIMEOUT_MS).expect("i64")
    );

    store
        .record_at(" Cal ", "app:calendar", 1_700_000_001_000)
        .expect("record 1");
    assert_eq!(store.usage_count("app:calendar"), 1);
    assert_eq!(store.latched_item("cal"), None);

    store
        .record_at("cal", "app:calendar", 1_700_000_002_000)
        .expect("record 2");
    assert_eq!(store.usage_count("app:calendar"), 2);
    assert_eq!(store.latched_item("CAL").as_deref(), Some("app:calendar"));

    // Competing launch resets prior consecutive count on the same normalized query.
    store
        .record_at("cal", "app:calculator", 1_700_000_003_000)
        .expect("record competing");
    assert_eq!(store.latched_item("cal"), None);
    store
        .record_at("cal", "app:calculator", 1_700_000_004_000)
        .expect("record competing 2");
    assert_eq!(store.latched_item("cal").as_deref(), Some("app:calculator"));
    assert_eq!(store.usage_counts().get("app:calendar"), Some(&2));
    assert_eq!(store.usage_counts().get("app:calculator"), Some(&2));
    drop(store);

    let reopened = SqliteFrecencyStore::open(&db_path).expect("reopen WAL sqlite store");
    assert_eq!(reopened.usage_count("app:calendar"), 2);
    assert_eq!(reopened.usage_count("app:calculator"), 2);
    assert_eq!(
        reopened.latched_item("cal").as_deref(),
        Some("app:calculator")
    );
}

#[test]
fn corrupt_sqlite_file_quarantines_to_corrupt_backup_and_recovers_cleanly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("damaged.sqlite");
    let bad_bytes = b"NOT_A_VALID_SQLITE3_HEADER_PAYLOAD_CORRUPTED_BYTES";
    std::fs::write(&db_path, bad_bytes).expect("seed corrupt sqlite file");

    let recovered = SqliteFrecencyStore::open(&db_path).expect("recover from corrupt sqlite");
    assert_eq!(recovered.journal_mode().expect("wal"), "wal");
    assert_eq!(
        std::fs::read(corrupt_backup_path(&db_path)).expect("corrupt backup preserved"),
        bad_bytes
    );

    recovered
        .record_at("term", "app:terminal", 1_700_000_010_000)
        .expect("write after recovery");
    assert_eq!(recovered.usage_count("app:terminal"), 1);
}

#[cfg(unix)]
#[test]
fn symlink_rejection_guards_sqlite_main_sidecars_parent_and_json_stores() {
    let dir = tempfile::tempdir().expect("tempdir");
    let victim = dir.path().join("victim.dat");
    std::fs::write(&victim, b"DO_NOT_TOUCH").expect("write victim");

    // 1. Main SQLite DB path is a symlink.
    let db_dir = dir.path().join("db1");
    std::fs::create_dir_all(&db_dir).expect("db1");
    let linked_db = db_dir.join("frecency.sqlite");
    std::os::unix::fs::symlink(&victim, &linked_db).expect("symlink db");
    let err = SqliteFrecencyStore::open(&linked_db)
        .err()
        .expect("reject symlinked sqlite db");
    assert!(err.to_string().contains("symlink"), "{err}");
    assert_eq!(
        std::fs::read(&victim).expect("victim intact"),
        b"DO_NOT_TOUCH"
    );

    // 2. WAL sidecar (`-wal`) is a pre-planted symlink even when main DB doesn't exist yet.
    let db_dir2 = dir.path().join("db2");
    std::fs::create_dir_all(&db_dir2).expect("db2");
    let clean_db = db_dir2.join("frecency.sqlite");
    std::os::unix::fs::symlink(&victim, db_dir2.join("frecency.sqlite-wal")).expect("symlink -wal");
    let wal_err = SqliteFrecencyStore::open(&clean_db)
        .err()
        .expect("reject symlinked -wal sidecar");
    assert!(wal_err.to_string().contains("symlink"), "{wal_err}");
    assert_eq!(
        std::fs::read(&victim).expect("victim intact"),
        b"DO_NOT_TOUCH"
    );

    // 3. Parent directory is a symlink.
    let real_parent = dir.path().join("real_parent");
    std::fs::create_dir_all(&real_parent).expect("real_parent");
    let linked_parent = dir.path().join("linked_parent");
    std::os::unix::fs::symlink(&real_parent, &linked_parent).expect("symlink parent");
    let parent_err = SqliteFrecencyStore::open(&linked_parent.join("frecency.sqlite"))
        .err()
        .expect("reject symlinked parent dir");
    assert!(parent_err.to_string().contains("symlink"), "{parent_err}");

    // 4. QuicklinkStore and SnippetStore refuse to delete or overwrite symlinked JSON files.
    let json_dir = dir.path().join("json_cfg");
    std::fs::create_dir_all(&json_dir).expect("json_cfg");
    let ql_link = json_dir.join("quicklinks.json");
    let snip_link = json_dir.join("snippets.json");
    std::os::unix::fs::symlink(&victim, &ql_link).expect("symlink quicklinks");
    std::os::unix::fs::symlink(&victim, &snip_link).expect("symlink snippets");

    let ql = QuicklinkStore::new(&json_dir);
    assert_eq!(ql.list().len(), 3);
    assert!(
        std::fs::symlink_metadata(&ql_link)
            .expect("ql symlink still present")
            .file_type()
            .is_symlink()
    );
    let ql_err = ql
        .upsert(
            None,
            "Test".into(),
            "tst".into(),
            "https://example.com".into(),
        )
        .unwrap_err();
    assert!(ql_err.to_string().contains("symlink"), "{ql_err}");

    let snip = SnippetStore::new(&json_dir);
    assert_eq!(snip.list().len(), 6);
    assert!(
        std::fs::symlink_metadata(&snip_link)
            .expect("snip symlink still present")
            .file_type()
            .is_symlink()
    );
    let snip_err = snip
        .upsert(None, "Test".into(), vec!["tst".into()], "body".into())
        .unwrap_err();
    assert!(snip_err.to_string().contains("symlink"), "{snip_err}");
    assert_eq!(
        std::fs::read(&victim).expect("victim intact"),
        b"DO_NOT_TOUCH"
    );
}
