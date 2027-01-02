//! Hermetic SQLite snapshot, live-lock tolerance, WAL stamp invalidation, and symlink rejection tests.

#[cfg(unix)]
use spark_plugin_sdk::browser_config::EnabledBrowsers;

use super::{create_synthetic_sqlite_db, web_url};
#[cfg(unix)]
use crate::bookmarks::read_chromium_bookmarks_file;
use crate::bookmarks::read_firefox_bookmarks_sqlite;
#[cfg(unix)]
use crate::cdp::read_devtools_port_file;
#[cfg(unix)]
use crate::firefox_lz4::collect_tabs_from_profiles_dir;
use crate::fs_guard::suffix_path;
use crate::history::{
    read_chromium_history_sqlite, read_firefox_history_sqlite, read_safari_history_sqlite,
};
#[cfg(unix)]
use crate::profiles::{HostPlatform, discover_browser_profiles_in};

#[test]
fn sqlite_history_and_bookmarks_handle_corrupt_truncated_locked_and_clean_up_snapshots() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Truncated & corrupt non-SQLite files fail fast without leaving temp snapshots.
    let truncated = dir.path().join("truncated.sqlite");
    std::fs::write(&truncated, b"SQLite").expect("write short");
    assert!(read_chromium_history_sqlite(&truncated, "chrome", "Chrome", "Default", 10).is_err());

    let bad_magic = dir.path().join("corrupt.sqlite");
    std::fs::write(&bad_magic, vec![b'X'; 512]).expect("write garbage");
    assert!(read_safari_history_sqlite(&bad_magic, 10).is_err());

    // 2. Chromium History DB (older schema without `hidden` column exercises fallback query!).
    let chrome_db = dir.path().join("History");
    let u_rust = web_url("rust.example", "手册");
    let u_idn = web_url("例え.example", "🚀");
    let u_data = "data:text/html,evil";
    create_synthetic_sqlite_db(
        &chrome_db,
        &format!(
            "CREATE TABLE target_db.urls (url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER);
             INSERT INTO target_db.urls VALUES ('{u_rust}', 'Rust 语言\n指南', 12, 13360000000000000);
             INSERT INTO target_db.urls VALUES ('{u_idn}', 'IDN 站点 🚀', 5, 13360000050000000);
             INSERT INTO target_db.urls VALUES ('{u_data}', 'Smuggled', 99, 13360000090000000);"
        ),
    );

    let count_temp_snapshots = || {
        let prefix = crate::sqlite_snapshot::current_thread_snapshot_prefix();
        std::fs::read_dir(std::env::temp_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .count()
    };

    assert_eq!(count_temp_snapshots(), 0);
    let capped_hist =
        read_chromium_history_sqlite(&chrome_db, "chrome", "Chrome", "Default", 1).expect("cap 1");
    assert_eq!(capped_hist.len(), 1);
    assert_eq!(capped_hist[0].url, u_idn);
    assert_eq!(capped_hist[0].title, "IDN 站点 🚀");

    let full_hist = read_chromium_history_sqlite(&chrome_db, "chrome", "Chrome", "Default", 50)
        .expect("chrome history");
    assert_eq!(full_hist.len(), 2);
    assert_eq!(full_hist[1].title, "Rust 语言 指南");
    assert_eq!(
        count_temp_snapshots(),
        0,
        "temporary 0700 snapshot directories must be cleaned up on drop"
    );

    // 3. Simulate a browser holding an EXCLUSIVE write lock on the live DB file while Spark queries:
    // because `query_browser_sqlite_snapshot` copies bytes into a private 0700 snapshot without
    // acquiring any SQLite lock on `locked_db`, reading succeeds cleanly without blocking!
    let locked_db = dir.path().join("LockedHistory");
    std::fs::copy(&chrome_db, &locked_db).expect("copy locked_db");
    let scratch = tempfile::tempdir().expect("lock scratch");
    let lock_seed = scratch.path().join("seed.sqlite");
    std::fs::write(&lock_seed, b"").expect("seed");
    std::fs::write(suffix_path(&lock_seed, "-wal"), b"x").expect("seed wal");
    let locked_str = locked_db.to_str().expect("utf8").replace('\'', "''");
    spark_plugin_sdk::sqlite_io::with_sqlite_readonly(&lock_seed, "hold-excl-lock", |conn| {
        conn.pragma_update(None, "query_only", false)?;
        conn.execute_batch(&format!(
            "ATTACH DATABASE '{locked_str}' AS live_browser;
             PRAGMA live_browser.locking_mode = EXCLUSIVE;
             BEGIN EXCLUSIVE;
             INSERT INTO live_browser.urls VALUES ('{}', 'Uncommitted', 1, 13360000100000000);",
            web_url("pending.example", "tx")
        ))?;
        // While `live_browser` is locked EXCLUSIVE inside an uncommitted transaction:
        let snap_rows =
            read_chromium_history_sqlite(&locked_db, "chrome", "Chrome", "Default", 50)?;
        assert_eq!(snap_rows.len(), 2);
        let _ = conn.execute_batch("ROLLBACK; DETACH DATABASE live_browser;");
        Ok(())
    })
    .expect("read while exclusively locked");
    assert_eq!(count_temp_snapshots(), 0);

    // 4. Safari History.db + Firefox places.sqlite (both history and bookmarks).
    let safari_db = dir.path().join("History.db");
    let u_safari = web_url("apple.example", "swift");
    create_synthetic_sqlite_db(
        &safari_db,
        &format!(
            "CREATE TABLE target_db.history_items (id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
             CREATE TABLE target_db.history_visits (id INTEGER PRIMARY KEY, history_item INTEGER, title TEXT, visit_time REAL);
             INSERT INTO target_db.history_items VALUES (1, '{u_safari}', 7);
             INSERT INTO target_db.history_visits VALUES (10, 1, 'Swift 文档 🍎', 757382400.5);"
        ),
    );
    let safari_rows = read_safari_history_sqlite(&safari_db, 20).expect("safari history");
    assert_eq!(safari_rows.len(), 1);
    assert_eq!(safari_rows[0].title, "Swift 文档 🍎");
    assert!(safari_rows[0].last_visit_unix_us > 1_700_000_000_000_000);

    let ff_db = dir.path().join("places.sqlite");
    let u_ff = web_url("mozilla.example", "firefox");
    create_synthetic_sqlite_db(
        &ff_db,
        &format!(
            "CREATE TABLE target_db.moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
             CREATE TABLE target_db.moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT, lastModified INTEGER);
             INSERT INTO target_db.moz_places VALUES (1, '{u_ff}', 'Firefox 浏览器', 9, 1700000000000000);
             INSERT INTO target_db.moz_places VALUES (2, 'place:sort=8', 'Recent', 1, 1700000000000000);
             INSERT INTO target_db.moz_bookmarks VALUES (10, 2, NULL, 0, 'Toolbar 🦊', 1700000000000000);
             INSERT INTO target_db.moz_bookmarks VALUES (11, 1, 1, 10, 'MDN 指南', 1700000000000000);
             INSERT INTO target_db.moz_bookmarks VALUES (12, 1, 2, 10, 'Smart Place', 1700000000000000);"
        ),
    );
    let ff_hist = read_firefox_history_sqlite(&ff_db, "default-release", 20).expect("ff history");
    assert_eq!(ff_hist.len(), 1);
    assert_eq!(ff_hist[0].url, u_ff);

    let ff_bm = read_firefox_bookmarks_sqlite(&ff_db, "default-release", 20).expect("ff bookmarks");
    assert_eq!(ff_bm.len(), 1);
    assert_eq!(ff_bm[0].title, "MDN 指南");
    assert_eq!(ff_bm[0].folder, "Toolbar 🦊");
    assert_eq!(count_temp_snapshots(), 0);
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_across_profiles_bookmarks_sqlite_sidecars_cdp_and_firefox_lz4() {
    use std::os::unix::fs::symlink;

    let outside = tempfile::tempdir().expect("outside dir");
    let secret_bm = outside.path().join("OutsideBookmarks");
    std::fs::write(
        &secret_bm,
        serde_json::json!({
            "roots": {"bookmark_bar": {"type": "folder", "name": "B", "children": [
                {"type": "url", "name": "Leak", "url": web_url("leak.example", "1")}
            ]}}
        })
        .to_string(),
    )
    .expect("write secret bm");

    let secret_db = outside.path().join("outside.sqlite");
    create_synthetic_sqlite_db(
        &secret_db,
        &format!(
            "CREATE TABLE target_db.urls (url TEXT, title TEXT, visit_count INTEGER, last_visit_time INTEGER);
             INSERT INTO target_db.urls VALUES ('{}', 'Secret', 1, 13360000000000000);",
            web_url("secret.example", "db")
        ),
    );

    let home = tempfile::tempdir().expect("home");
    let chrome_root = home.path().join(".config/google-chrome");
    let default_prof = chrome_root.join("Default");
    std::fs::create_dir_all(&default_prof).expect("mkdir default");

    let sym_bm = default_prof.join("Bookmarks");
    symlink(&secret_bm, &sym_bm).expect("symlink bookmarks");
    assert!(read_chromium_bookmarks_file(&sym_bm, "chrome", "Chrome", "Default", 10).is_err());

    let sym_db = default_prof.join("History");
    symlink(&secret_db, &sym_db).expect("symlink history");
    assert!(read_chromium_history_sqlite(&sym_db, "chrome", "Chrome", "Default", 10).is_err());

    let real_outside_prof = outside.path().join("RealProf");
    std::fs::create_dir_all(&real_outside_prof).expect("mkdir outside prof");
    std::fs::copy(&secret_bm, real_outside_prof.join("Bookmarks")).expect("copy bm");
    symlink(&real_outside_prof, chrome_root.join("Profile 1")).expect("symlink profile dir");

    assert!(
        discover_browser_profiles_in(home.path(), HostPlatform::Linux, EnabledBrowsers::default())
            .is_empty(),
        "symlinked profile dirs and symlinked files must be rejected"
    );

    let wal_dir = tempfile::tempdir().expect("wal dir");
    let real_db = wal_dir.path().join("History");
    std::fs::copy(&secret_db, &real_db).expect("copy real db");
    let fake_wal = outside.path().join("fake.wal");
    std::fs::write(&fake_wal, b"malicious-wal").expect("write fake wal");
    symlink(&fake_wal, suffix_path(&real_db, "-wal")).expect("symlink wal");
    assert!(
        read_chromium_history_sqlite(&real_db, "chrome", "Chrome", "Default", 10).is_err(),
        "symlinked -wal sidecar must be rejected"
    );

    let cdp_dir = tempfile::tempdir().expect("cdp dir");
    let outside_port = outside.path().join("port");
    std::fs::write(&outside_port, "9333\n/devtools/browser\n").expect("write port");
    symlink(&outside_port, cdp_dir.path().join("DevToolsActivePort")).expect("symlink port");
    assert!(read_devtools_port_file(cdp_dir.path()).is_none());

    let ff_root = tempfile::tempdir().expect("ff root");
    symlink(&real_outside_prof, ff_root.path().join("sym.default")).expect("symlink ff prof");
    assert!(collect_tabs_from_profiles_dir(ff_root.path(), true).is_empty());
}
