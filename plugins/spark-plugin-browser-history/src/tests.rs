use std::collections::HashMap;

use spark_plugin_guest::{
    ActionKind, ActiveContext, FsDirEntry, HostApi, QueryInput, SparkGuestPlugin,
};

use super::query_with;
use super::rank::{blended, chrome_to_unix_us, safari_to_unix_us};

struct Sql {
    fail_first: bool,
    body: String,
}

struct Host {
    sources: Result<String, String>,
    os: String,
    home: Option<String>,
    canceled: bool,
    dirs: HashMap<String, Vec<FsDirEntry>>,
    sql: HashMap<String, Sql>,
    hits: std::cell::RefCell<HashMap<String, usize>>,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/c".into(),
            cache_dir: "/k".into(),
            home_dir: self.home.clone(),
            desktop_dir: None,
        })
    }
    fn browser_enabled_sources_json(&self) -> Result<String, String> {
        self.sources.clone()
    }
    fn fs_list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
        self.dirs
            .get(path)
            .cloned()
            .ok_or_else(|| format!("missing {path}"))
    }
    fn fs_sqlite_query(&self, db: &str, sql: &str, params: &str) -> Result<String, String> {
        *self
            .hits
            .borrow_mut()
            .entry(format!("{db}|{sql}|{params}"))
            .or_insert(0) += 1;
        let query = self.sql.get(db).ok_or_else(|| format!("missing {db}"))?;
        if query.fail_first && sql.contains("hidden") {
            return Err("no hidden column".into());
        }
        if query.fail_first && sql.contains("hv.title") {
            return Err("no title".into());
        }
        Ok(query.body.clone())
    }
}

fn dir(name: &str, path: &str) -> FsDirEntry {
    FsDirEntry {
        name: name.into(),
        path: path.into(),
        is_dir: true,
        size: 0,
    }
}

fn q(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 10,
    }
}

fn chrome_stamp(unix_us: i64) -> i64 {
    unix_us + 11_644_473_600_000_000
}

#[test]
fn converts_browser_clocks_and_blends_recency() {
    assert_eq!(chrome_to_unix_us("11644473600000000"), 0);
    assert_eq!(chrome_to_unix_us("not"), 0);
    assert!(safari_to_unix_us("0.0") > 0);
    assert_eq!(safari_to_unix_us("nan"), 0);
    assert!(blended(2, 5_000_000, 3) > blended(2, 1_000_000, 900));
    assert!(blended(2, 0, 0) > blended(1, 9_000_000_000, 10));
}

#[test]
fn manifest_is_trigger_gated() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::HistoryPlugin::info();
    assert!(manifest.contains("trigger = \"hist\""));
    assert!(manifest.contains("global = false"));
    assert_eq!(info.default_trigger, "hist");
    let host = sample(false);
    assert!(query_with(&host, q(None, "rocket")).unwrap().is_empty());
    assert!(
        query_with(&host, q(Some("bh"), "rocket"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn ranks_history_and_falls_back_when_sql_shape_differs() {
    let host = sample(true);
    let items = query_with(&host, q(Some("hist"), "")).unwrap_or_else(|err| {
        panic!(
            "query {err} hits {:?}",
            host.hits.borrow().keys().collect::<Vec<_>>()
        )
    });
    assert_eq!(items[0].title, "Newer");
    assert!(
        items
            .iter()
            .any(|item| item.badge.as_deref() == Some("Safari"))
    );
    assert!(items.iter().any(|item| item.title == "News"));
    assert_eq!(
        items
            .iter()
            .find(|item| item.title == "Newer")
            .unwrap()
            .primary_action
            .kind,
        ActionKind::OpenUrl
    );
    let filtered = query_with(&host, q(Some("hist"), "news")).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].secondary_actions[0].kind, ActionKind::CopyText);
    let hit_keys: Vec<String> = host.hits.borrow().keys().cloned().collect();
    assert!(hit_keys.iter().any(|k| k.contains("IFNULL(hidden, 0) = 0")));
    assert!(
        hit_keys
            .iter()
            .any(|k| k.contains("FROM urls WHERE IFNULL(url, '') != '' ORDER BY"))
    );
    assert!(hit_keys.iter().any(|k| k.contains("hv.title")));
    assert!(
        hit_keys
            .iter()
            .any(|k| k.contains("SELECT hi.url, hi.url,"))
    );
}

#[test]
fn merges_duplicate_urls_and_reports_source_errors() {
    let mut host = sample(false);
    let old = chrome_stamp(1_000_000);
    let new = chrome_stamp(9_000_000);
    host.sql
        .get_mut("/macos/me/Library/Application Support/Google/Chrome/Default/History")
        .unwrap()
        .body = format!(
        r#"[["https://same.example/","Old",1,"{old}"],["HTTPS://SAME.EXAMPLE:443#frag","",2,"{new}"],["javascript:alert(1)","Evil",9,"{new}"]]"#
    );
    let items = query_with(&host, q(Some("hist"), "same.example")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Old");
    host.sources = Err("down".into());
    assert!(
        query_with(&host, q(Some("hist"), ""))
            .unwrap_err()
            .contains("down")
    );
    host.sources = Ok("[]".into());
    assert!(
        query_with(&host, q(Some("hist"), ""))
            .unwrap_err()
            .contains("JSON object")
    );
    host.sources = Ok("nope".into());
    assert!(
        query_with(&host, q(Some("hist"), ""))
            .unwrap_err()
            .contains("browser sources:")
    );
    host.sources = Ok(r#"{"chrome":false,"safari":false,"firefox":false}"#.into());
    assert!(query_with(&host, q(Some("hist"), "")).unwrap().is_empty());
    assert!(
        super::HistoryPlugin::execute("open".into(), String::new())
            .unwrap_err()
            .contains("unsupported history action")
    );
}

fn sample(fallback: bool) -> Host {
    let chrome = "/macos/me/Library/Application Support/Google/Chrome";
    let profile = format!("{chrome}/Default");
    let firefox = "/macos/me/Library/Application Support/Firefox/Profiles";
    let fx = format!("{firefox}/p");
    let mut dirs = HashMap::new();
    dirs.insert(
        chrome.into(),
        vec![
            dir("Default", &profile),
            dir("Shader", &format!("{chrome}/Shader")),
        ],
    );
    dirs.insert(firefox.into(), vec![dir("p", &fx)]);
    let newer = chrome_stamp(1_700_000_000_000_000);
    let older = chrome_stamp(1_600_000_000_000_000);
    let mut sql = HashMap::new();
    sql.insert(format!("{profile}/History"), Sql { fail_first: fallback, body: format!(r#"[["https://new.example","Newer",4,"{newer}"],["https://old.example","Older",1,"{older}"]]"#) });
    sql.insert(
        "/macos/me/Library/Safari/History.db".into(),
        Sql {
            fail_first: fallback,
            body: r#"[["https://safari.example","Safari Page",3,"600000000.0"]]"#.into(),
        },
    );
    sql.insert(
        format!("{fx}/places.sqlite"),
        Sql {
            fail_first: false,
            body:
                r#"[["https://news.example","News",8,"500000000000"],["place:root","Skip",1,"1"]]"#
                    .into(),
        },
    );
    Host {
        sources: Ok(r#"{"chrome":true,"safari":true,"firefox":true}"#.into()),
        os: "macos".into(),
        home: Some("/macos/me".into()),
        canceled: false,
        dirs,
        sql,
        hits: std::cell::RefCell::new(HashMap::new()),
    }
}

#[test]
fn discovers_windows_and_linux_gnome_history_roots() {
    use super::load::{HostOs, chromium_roots, detect_os, firefox_roots};

    assert_eq!(detect_os("windows"), HostOs::Windows);
    assert_eq!(detect_os("Linux"), HostOs::Linux);
    assert_eq!(detect_os("macos"), HostOs::Macos);

    let win_cr = chromium_roots(HostOs::Windows, r"C:\Accounts\alice");
    for (id, expected) in [
        (
            "chrome",
            r"C:\Accounts\alice\AppData\Local\Google\Chrome\User Data",
        ),
        (
            "edge",
            r"C:\Accounts\alice\AppData\Local\Microsoft\Edge\User Data",
        ),
        (
            "brave",
            r"C:\Accounts\alice\AppData\Local\BraveSoftware\Brave-Browser\User Data",
        ),
        (
            "vivaldi",
            r"C:\Accounts\alice\AppData\Local\Vivaldi\User Data",
        ),
    ] {
        assert!(
            win_cr
                .iter()
                .any(|(cand, _, p)| *cand == id && p == expected),
            "missing {id}: {expected}"
        );
    }
    assert_eq!(
        firefox_roots(HostOs::Windows, r"C:\Accounts\alice"),
        vec![r"C:\Accounts\alice\AppData\Roaming\Mozilla\Firefox\Profiles".to_owned()]
    );

    let linux_cr = chromium_roots(HostOs::Linux, "/srv/acct/alice");
    assert!(
        linux_cr
            .iter()
            .any(|(id, _, p)| *id == "chromium" && p == "/srv/acct/alice/.config/chromium")
    );
    let linux_fx = firefox_roots(HostOs::Linux, "/srv/acct/alice");
    assert!(linux_fx.contains(&"/srv/acct/alice/.mozilla/firefox".to_owned()));
    assert!(linux_fx.contains(&"/srv/acct/alice/snap/firefox/common/.mozilla/firefox".to_owned()));
    assert!(
        linux_fx
            .contains(&"/srv/acct/alice/.var/app/org.mozilla.firefox/.mozilla/firefox".to_owned())
    );

    let mut win_host = sample(false);
    win_host.os = "windows".into();
    win_host.home = Some(r"C:\Accounts\alice".into());
    win_host.sources = Ok(r#"{"brave":true,"safari":true,"firefox":true}"#.into());
    let brave_dir = r"C:\Accounts\alice\AppData\Local\BraveSoftware\Brave-Browser\User Data";
    let brave_prof =
        r"C:\Accounts\alice\AppData\Local\BraveSoftware\Brave-Browser\User Data\Default";
    win_host
        .dirs
        .insert(brave_dir.into(), vec![dir("Default", brave_prof)]);
    let stamp = chrome_stamp(1_710_000_000_000_000);
    win_host.sql.insert(
        format!(r"{brave_prof}\History"),
        Sql {
            fail_first: false,
            body: format!(r#"[["https://brave.example","Brave Win",5,"{stamp}"]]"#),
        },
    );
    let items = query_with(&win_host, q(Some("hist"), "")).unwrap();
    assert!(
        items
            .iter()
            .any(|i| i.title == "Brave Win" && i.badge.as_deref() == Some("Brave"))
    );
    assert!(!items.iter().any(|i| i.badge.as_deref() == Some("Safari")));
}
