//! Hermetic cross-OS unit tests for URL scheme safety, UTF-8/IDN/CJK/emoji preservation,
//! JSON bookmarks parsing, mtime caching, and cross-OS profile discovery.

mod sqlite_and_symlinks;

use std::path::Path;

use spark_plugin_sdk::browser_config::{BrowserSourceStore, EnabledBrowsers};

use crate::bookmarks::{
    MAX_BOOKMARK_FOLDER_DEPTH, collect_browser_bookmarks_in, parse_chromium_bookmarks_json,
    read_chromium_bookmarks_file,
};
use crate::fs_guard::suffix_path;
use crate::history::collect_browser_history_in;
use crate::parse::{
    MAX_TAB_TITLE_CHARS, sanitize_http_url, sanitize_listed_url, sanitize_page_url,
    sanitize_single_line_title,
};
use crate::profiles::{BrowserProfileKind, HostPlatform, discover_browser_profiles_in};

pub(super) fn scheme_url(scheme: &str, rest: &str) -> String {
    format!("{scheme}{}{rest}", concat!(":", "//"))
}

pub(super) fn web_url(host: &str, path: &str) -> String {
    scheme_url("https", &format!("{host}/{path}"))
}

pub(super) fn plain_http_url(host: &str, path: &str) -> String {
    scheme_url("http", &format!("{host}/{path}"))
}

/// Materializes a real SQLite3 database on disk using `spark_plugin_sdk::sqlite_io`'s
/// bundled libsqlite3 engine without requiring any external `sqlite3` CLI tool.
pub(super) fn create_synthetic_sqlite_db(target: &Path, sql_batch: &str) {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).expect("create target parent");
    }
    std::fs::write(target, b"").expect("precreate empty target sqlite file");
    let scratch = tempfile::tempdir().expect("scratch tempdir");
    let seed = scratch.path().join("seed.sqlite");
    let seed_wal = suffix_path(&seed, "-wal");
    std::fs::write(&seed, b"").expect("seed file");
    std::fs::write(&seed_wal, b"x").expect("seed wal trigger");

    let target_str = target.to_str().expect("utf8 path").replace('\'', "''");
    spark_plugin_sdk::sqlite_io::with_sqlite_readonly(&seed, "synth-builder", |conn| {
        conn.pragma_update(None, "query_only", false)?;
        let attach = format!("ATTACH DATABASE '{target_str}' AS target_db;");
        conn.execute_batch(&attach)?;
        let exec_res = conn.execute_batch(sql_batch);
        let _ = conn.execute_batch("DETACH DATABASE target_db;");
        exec_res?;
        Ok(())
    })
    .expect("build synthetic sqlite database");
    assert!(target.is_file(), "synthetic sqlite file must exist");
}

#[test]
fn url_sanitizers_block_dangerous_schemes_and_preserve_utf8_and_idn() {
    let blocked_cases = [
        "javascript:alert(1)".to_owned(),
        "  JaVaScRiPt:void(0) ".to_owned(),
        "vbscript:Execute(1)".to_owned(),
        "data:text/html,<script>alert(1)</script>".to_owned(),
        scheme_url("file", "/etc/passwd"),
        scheme_url("FILE", "localhost/private"),
        format!("blob:{}", plain_http_url("127.0.0.1", "abc")),
        format!("filesystem:{}", plain_http_url("127.0.0.1", "temp/a")),
        format!("view-source:{}", scheme_url("file", "/etc/passwd")),
        scheme_url("devtools", "devtools/bundled/inspector.html"),
        scheme_url("chrome-devtools", "devtools/bundled/inspector.html"),
        "about:srcdoc".to_owned(),
        "missing value".to_owned(),
        "no-scheme-at-all".to_owned(),
        format!("{}missing-scheme", concat!(":", "//")),
        format!("{}\r\nInjected: 1", web_url("example.com", "a")),
        format!("{}\0nul", web_url("example.com", "a")),
        format!("{} space", web_url("example.com", "a")),
    ];
    for blocked in &blocked_cases {
        assert!(
            sanitize_listed_url(blocked).is_none(),
            "listed_url must block {blocked:?}"
        );
        assert!(
            sanitize_page_url(blocked).is_none(),
            "page_url must block {blocked:?}"
        );
        assert!(
            sanitize_http_url(blocked).is_none(),
            "http_url must block {blocked:?}"
        );
    }

    assert!(sanitize_page_url("about:blank").is_none());
    let chrome_settings = scheme_url("chrome", "settings");
    assert!(sanitize_http_url(&chrome_settings).is_none());
    assert!(sanitize_listed_url(&chrome_settings).is_some());

    let idn_unicode = web_url("例え.example", "文档/搜索?q=🚀&lang=zh-CN#节");
    let idn_punycode = plain_http_url("xn--r8jz45g.example:8080", "café");
    assert_eq!(sanitize_http_url(&idn_unicode), Some(idn_unicode.as_str()));
    assert_eq!(
        sanitize_http_url(&idn_punycode),
        Some(idn_punycode.as_str())
    );

    let noisy_title = format!("  \0\x1b中文\r\n\t标题🚀\x07  {} ", "字".repeat(600));
    let clean_title = sanitize_single_line_title(&noisy_title);
    assert_eq!(clean_title.chars().count(), MAX_TAB_TITLE_CHARS);
    assert!(clean_title.starts_with("中文 标题🚀 字"));
    assert!(!clean_title.chars().any(char::is_control));
}

#[test]
fn chromium_bookmarks_json_handles_bom_corrupt_deep_nesting_caps_and_caching() {
    for corrupt in [
        &b""[..],
        &b"{not-valid-json"[..],
        &b"[]"[..],
        &b"{\"version\": 1}"[..],
        &b"\xff\xfe\x00{\"roots\":{}}"[..],
    ] {
        assert!(
            parse_chromium_bookmarks_json(corrupt, "chrome", "Chrome", "Default", 100).is_err()
        );
    }

    let ok_url = web_url("docs.example", "rust-异步");
    let deep_url = web_url("deep.example", "unreachable");
    let bad_js = "javascript:alert(document.cookie)";
    let bad_file = scheme_url("file", "/var/secret");

    let mut deep_node = serde_json::json!({
        "type": "url",
        "name": "Too Deep",
        "url": deep_url,
    });
    for level in (0..40).rev() {
        deep_node = serde_json::json!({
            "type": "folder",
            "name": format!("F{level}"),
            "children": [deep_node],
        });
    }

    let doc = serde_json::json!({
        "roots": {
            "bookmark_bar": {
                "type": "folder",
                "name": "收藏夹栏\n",
                "children": [
                    {
                        "type": "url",
                        "name": "Rust 异步指南 🚀\t\r\n",
                        "url": ok_url,
                        "date_added": "13350000000000000"
                    },
                    {
                        "type": "url",
                        "name": "",
                        "url": plain_http_url("idn.example", "无标题")
                    },
                    {
                        "type": "url",
                        "name": "XSS",
                        "url": bad_js
                    },
                    {
                        "type": "url",
                        "name": "Local File",
                        "url": bad_file
                    },
                    deep_node
                ]
            }
        }
    });

    let mut payload = vec![0xEF, 0xBB, 0xBF];
    payload.extend_from_slice(doc.to_string().as_bytes());

    let capped_one =
        parse_chromium_bookmarks_json(&payload, "brave", "Brave", "Default", 1).expect("parse 1");
    assert_eq!(capped_one.len(), 1);

    let all =
        parse_chromium_bookmarks_json(&payload, "brave", "Brave", "Default", 50).expect("parse");
    assert_eq!(
        all.len(),
        2,
        "deep (> {MAX_BOOKMARK_FOLDER_DEPTH}) and unsafe URLs dropped"
    );
    assert_eq!(all[0].title, "Rust 异步指南 🚀");
    assert_eq!(all[0].folder, "收藏夹栏");
    assert!(all[0].last_used_unix_us > 0);
    assert_eq!(all[1].title, all[1].url);

    let dir = tempfile::tempdir().expect("tempdir");
    let bm_path = dir.path().join("Bookmarks");
    std::fs::write(&bm_path, &payload).expect("write bookmarks");

    let first =
        read_chromium_bookmarks_file(&bm_path, "chrome", "Chrome", "Default", 50).expect("read 1");
    assert_eq!(first.len(), 2);
    let second =
        read_chromium_bookmarks_file(&bm_path, "chrome", "Chrome", "Default", 50).expect("cached");
    assert_eq!(first, second);

    let updated_doc = serde_json::json!({
        "roots": {
            "bookmark_bar": {
                "type": "folder",
                "name": "Bar",
                "children": [
                    {"type": "url", "name": "One", "url": web_url("one.example", "1")},
                    {"type": "url", "name": "Two", "url": web_url("two.example", "2")},
                    {"type": "url", "name": "Three", "url": web_url("three.example", "3")}
                ]
            }
        }
    });
    std::fs::write(&bm_path, updated_doc.to_string()).expect("overwrite bookmarks");
    let refreshed = read_chromium_bookmarks_file(&bm_path, "chrome", "Chrome", "Default", 50)
        .expect("refreshed");
    assert_eq!(refreshed.len(), 3);
}

#[test]
fn cross_os_profile_discovery_collects_synthetic_macos_linux_and_windows_trees() {
    for platform in [
        HostPlatform::Macos,
        HostPlatform::Linux,
        HostPlatform::Windows,
    ] {
        let home = tempfile::tempdir().expect("synthetic home");
        let chrome_rel = match platform {
            HostPlatform::Macos => "Library/Application Support/Google/Chrome/Default",
            HostPlatform::Linux => ".config/google-chrome/Default",
            HostPlatform::Windows => "AppData/Local/Google/Chrome/User Data/Default",
        };
        let ff_rel = match platform {
            HostPlatform::Macos => {
                "Library/Application Support/Firefox/Profiles/abcd.default-release"
            }
            HostPlatform::Linux => "snap/firefox/common/.mozilla/firefox/abcd.default-release",
            HostPlatform::Windows => {
                "AppData/Roaming/Mozilla/Firefox/Profiles/abcd.default-release"
            }
        };

        let chrome_prof = home.path().join(chrome_rel);
        let ff_prof = home.path().join(ff_rel);
        std::fs::create_dir_all(&chrome_prof).expect("mkdir chrome");
        std::fs::create_dir_all(&ff_prof).expect("mkdir ff");

        let bm_url = web_url("spark.example", "guide");
        let bm_json = serde_json::json!({
            "roots": {
                "bookmark_bar": {
                    "type": "folder",
                    "name": "Toolbar",
                    "children": [{"type": "url", "name": "Spark Guide", "url": bm_url}]
                }
            }
        });
        std::fs::write(chrome_prof.join("Bookmarks"), bm_json.to_string()).expect("write bm");

        let hist_url = web_url("crates.example", "tokio");
        create_synthetic_sqlite_db(
            &ff_prof.join("places.sqlite"),
            &format!(
                "CREATE TABLE target_db.moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
                 CREATE TABLE target_db.moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT, lastModified INTEGER);
                 INSERT INTO target_db.moz_places VALUES (1, '{hist_url}', 'Tokio Runtime', 4, 1710000000000000);"
            ),
        );

        let all_on = EnabledBrowsers::default();
        let discovered = discover_browser_profiles_in(home.path(), platform, all_on);
        assert_eq!(discovered.len(), 2, "platform={platform:?}");
        assert_eq!(discovered[0].kind, BrowserProfileKind::Chromium);
        assert_eq!(discovered[1].kind, BrowserProfileKind::Firefox);

        let bookmarks = collect_browser_bookmarks_in(home.path(), platform, all_on, 50);
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].title, "Spark Guide");

        let history = collect_browser_history_in(home.path(), platform, all_on, 50);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].title, "Tokio Runtime");

        let cfg = tempfile::tempdir().expect("cfg");
        let store = BrowserSourceStore::new(cfg.path());
        store.set_enabled("chrome", false).expect("disable chrome");
        assert!(
            collect_browser_bookmarks_in(home.path(), platform, store.snapshot(), 50).is_empty()
        );
    }
}
