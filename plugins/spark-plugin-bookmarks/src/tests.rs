use std::collections::HashMap;

use spark_plugin_guest::{
    ActionKind, ActiveContext, FsDirEntry, HostApi, QueryInput, SparkGuestPlugin,
};

use super::load::parse_chromium;
use super::query_with;

pub(super) struct Host {
    sources: Result<String, String>,
    home: Option<String>,
    os: String,
    canceled: bool,
    dirs: HashMap<String, Vec<FsDirEntry>>,
    files: HashMap<String, Vec<u8>>,
    sql: HashMap<String, Result<String, String>>,
    context_err: bool,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        if self.context_err {
            return Err("no context".into());
        }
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
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: self.home.clone(),
            desktop_dir: None,
        })
    }

    fn fs_list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
        self.dirs
            .get(path)
            .cloned()
            .ok_or_else(|| format!("missing {path}"))
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| format!("missing {path}"))
    }

    fn fs_sqlite_query(&self, db_path: &str, _sql: &str, _params: &str) -> Result<String, String> {
        self.sql
            .get(db_path)
            .cloned()
            .unwrap_or(Err(format!("missing {db_path}")))
    }

    fn browser_enabled_sources_json(&self) -> Result<String, String> {
        self.sources.clone()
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

pub(super) fn query(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: Some("bm".into()),
        terms: terms.into(),
        limit: 10,
    }
}

pub(super) fn sample() -> Host {
    let chrome = "/macos/me/Library/Application Support/Google/Chrome";
    let profile = format!("{chrome}/Default");
    let firefox = "/macos/me/Library/Application Support/Firefox/Profiles";
    let fx = format!("{firefox}/abc.default");
    let mut dirs = HashMap::new();
    dirs.insert(
        chrome.into(),
        vec![
            dir("Default", &profile),
            dir("Cache", &format!("{chrome}/Cache")),
        ],
    );
    dirs.insert(firefox.into(), vec![dir("abc.default", &fx)]);
    let mut files = HashMap::new();
    files.insert(format!("{profile}/Bookmarks"), br#"{"roots":{"bookmark_bar":{"name":"Bar","type":"folder","children":[{"name":"Rocket","type":"url","url":"https://rock.example"},{"name":"","type":"url","url":"https://empty.example"},{"type":"url","url":""},{"name":"Evil","type":"url","url":"javascript:alert(1)"}]}}}"#.to_vec());
    files.insert(format!("{profile}/Broken"), b"not-json".to_vec());
    let mut sql = HashMap::new();
    sql.insert(
        format!("{fx}/places.sqlite"),
        Ok(r#"[["News","https://news.example","Daily"],["","https://skip.example",""],["File","file:///etc/passwd","Local"]]"#.into()),
    );
    Host {
        sources: Ok(r#"{"chrome":true,"firefox":true,"arc":false}"#.into()),
        home: Some("/macos/me".into()),
        os: "macos".into(),
        canceled: false,
        dirs,
        files,
        sql,
        context_err: false,
    }
}

#[test]
fn manifest_declares_bookmark_permissions() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::BookmarksPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("trigger = \"bm\""));
    assert!(manifest.contains("fs:read"));
    assert!(manifest.contains("~/.mozilla"));
}

#[test]
fn parses_nested_chromium_folders_and_skips_bad_json() {
    let marks = parse_chromium(
        r#"{"roots":{"other":{"name":"Work","type":"folder","children":[{"name":"Docs","type":"url","url":"https://docs.example"}]}}}"#,
        "Chrome",
        "Default",
    );
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].folder, "Work");
    assert_eq!(marks[0].title, "Docs");
    assert!(parse_chromium("{", "Chrome", "Default").is_empty());
}

#[test]
fn ranks_chromium_and_firefox_and_skips_disabled_browsers() {
    let host = sample();
    let items = query_with(&host, query("")).unwrap();
    let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.contains(&"Rocket"));
    assert!(titles.contains(&"https://empty.example"));
    assert!(titles.contains(&"News"));
    assert!(!titles.iter().any(|title| title.contains("skip")));
    let rocket = items.iter().find(|item| item.title == "Rocket").unwrap();
    assert_eq!(rocket.badge.as_deref(), Some("Chrome"));
    assert_eq!(rocket.primary_action.kind, ActionKind::OpenUrl);
    assert_eq!(rocket.secondary_actions[0].kind, ActionKind::CopyText);
    let nested = query_with(&host, query("news")).unwrap();
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].subtitle, "Daily · https://news.example");
    let mut disabled = sample();
    disabled.sources = Ok(r#"{"chrome":false,"firefox":false}"#.into());
    assert!(query_with(&disabled, query("")).unwrap().is_empty());
}

#[test]
fn errors_on_bad_sources_context_and_cancel() {
    let mut host = sample();
    host.sources = Err("sources down".into());
    assert!(
        query_with(&host, query(""))
            .unwrap_err()
            .contains("sources")
    );
    host.sources = Ok("[]".into());
    assert!(
        query_with(&host, query(""))
            .unwrap_err()
            .contains("JSON object")
    );
    host.sources = Ok(r#"{"chrome":true}"#.into());
    host.context_err = true;
    assert!(
        query_with(&host, query(""))
            .unwrap_err()
            .contains("no context")
    );
    host.context_err = false;
    host.home = None;
    assert!(query_with(&host, query("")).unwrap().is_empty());
    host.home = Some("/macos/me".into());
    host.canceled = true;
    assert!(query_with(&host, query("")).unwrap().is_empty());
    assert!(
        super::BookmarksPlugin::execute("open".into(), "x".into())
            .unwrap_err()
            .contains("unsupported bookmarks action")
    );
}

#[test]
fn linux_profile_roots_are_used() {
    let mut host = sample();
    host.os = "linux".into();
    host.home = Some("/srv/me".into());
    let chrome = "/srv/me/.config/google-chrome";
    let profile = format!("{chrome}/Profile 1");
    host.dirs
        .insert(chrome.into(), vec![dir("Profile 1", &profile)]);
    host.files.insert(
        format!("{profile}/Bookmarks"),
        br#"{"roots":{"bookmark_bar":{"type":"url","name":"Linux","url":"https://linux.example"}}}"#.to_vec(),
    );
    let items = query_with(&host, query("linux")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Linux");
}

#[test]
fn discovers_windows_and_linux_gnome_browser_roots() {
    use super::load::{HostOs, chromium_roots, detect_os, firefox_roots};

    assert_eq!(detect_os("Windows"), HostOs::Windows);
    assert_eq!(detect_os("linux"), HostOs::Linux);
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
    for (id, expected) in [
        ("chrome", "/srv/acct/alice/.config/google-chrome"),
        ("chromium", "/srv/acct/alice/.config/chromium"),
        (
            "brave",
            "/srv/acct/alice/.config/BraveSoftware/Brave-Browser",
        ),
    ] {
        assert!(
            linux_cr
                .iter()
                .any(|(cand, _, p)| *cand == id && p == expected),
            "missing {id}: {expected}"
        );
    }
    let linux_fx = firefox_roots(HostOs::Linux, "/srv/acct/alice");
    assert!(linux_fx.contains(&"/srv/acct/alice/.mozilla/firefox".to_owned()));
    assert!(linux_fx.contains(&"/srv/acct/alice/snap/firefox/common/.mozilla/firefox".to_owned()));
    assert!(
        linux_fx
            .contains(&"/srv/acct/alice/.var/app/org.mozilla.firefox/.mozilla/firefox".to_owned())
    );

    let mut win_host = sample();
    win_host.os = "windows".into();
    win_host.home = Some(r"C:\Accounts\alice".into());
    win_host.sources = Ok(r#"{"edge":true,"firefox":true}"#.into());
    let edge_dir = r"C:\Accounts\alice\AppData\Local\Microsoft\Edge\User Data";
    let edge_prof = r"C:\Accounts\alice\AppData\Local\Microsoft\Edge\User Data\Default";
    win_host
        .dirs
        .insert(edge_dir.into(), vec![dir("Default", edge_prof)]);
    win_host.files.insert(
        format!(r"{edge_prof}\Bookmarks"),
        br#"{"roots":{"bookmark_bar":{"type":"url","name":"EdgeDocs","url":"https://edge.example"}}}"#.to_vec(),
    );
    let fx_dir = r"C:\Accounts\alice\AppData\Roaming\Mozilla\Firefox\Profiles";
    let fx_prof = r"C:\Accounts\alice\AppData\Roaming\Mozilla\Firefox\Profiles\win.default";
    win_host
        .dirs
        .insert(fx_dir.into(), vec![dir("win.default", fx_prof)]);
    win_host.sql.insert(
        format!(r"{fx_prof}\places.sqlite"),
        Ok(r#"[["WinFx","https://winfx.example","Toolbar"]]"#.into()),
    );
    let win_items = query_with(&win_host, query("")).unwrap();
    assert!(
        win_items
            .iter()
            .any(|i| i.title == "EdgeDocs" && i.badge.as_deref() == Some("Edge"))
    );
    assert!(
        win_items
            .iter()
            .any(|i| i.title == "WinFx" && i.badge.as_deref() == Some("Firefox"))
    );
}
