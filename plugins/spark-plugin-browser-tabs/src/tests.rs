use spark_plugin_guest::{
    ActionKind, ActiveContext, BrowserTab, HostApi, QueryInput, SparkGuestPlugin,
};
use std::cell::RefCell;

use super::{execute_with, query_with};

struct Host {
    tabs: Result<Vec<BrowserTab>, String>,
    bundle: Option<String>,
    context_err: bool,
    canceled: bool,
    focused: RefCell<Option<(String, u32, u32)>>,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        if self.context_err {
            return Err("context".into());
        }
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: Some("Safari".into()),
            frontmost_bundle_id: self.bundle.clone(),
            frontmost_pid: Some(10),
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: Some("/macos/me".into()),
            desktop_dir: None,
        })
    }

    fn browser_list_tabs(&self) -> Result<Vec<BrowserTab>, String> {
        self.tabs.clone()
    }

    fn browser_focus_tab(
        &self,
        browser: &str,
        window_index: u32,
        tab_index: u32,
    ) -> Result<(), String> {
        *self.focused.borrow_mut() = Some((browser.to_owned(), window_index, tab_index));
        Ok(())
    }
}

fn tab(browser: &str, title: &str, url: &str, active: bool, index: u32) -> BrowserTab {
    BrowserTab {
        browser: browser.into(),
        window_index: 1,
        tab_index: index,
        title: title.into(),
        url: url.into(),
        active,
    }
}

fn query(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 20,
    }
}

fn host() -> Host {
    Host {
        tabs: Ok(vec![
            tab(
                "com.apple.Safari",
                "Rocket",
                "https://rock.example/a",
                true,
                1,
            ),
            tab(
                "com.google.Chrome",
                "Notes",
                "https://notes.example",
                false,
                2,
            ),
        ]),
        bundle: Some("com.google.Chrome".into()),
        context_err: false,
        canceled: false,
        focused: RefCell::new(None),
    }
}

#[test]
fn manifest_matches_plugin_info() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::BrowserTabsPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("trigger = \"tab\""));
    assert!(manifest.contains("global = true"));
    assert!(manifest.contains("browser:control"));
    assert_eq!(info.default_trigger, "tab");
}

#[test]
fn ranks_frontmost_browser_and_marks_the_active_tab() {
    let items = query_with(&host(), query(Some("tab"), "")).unwrap();
    assert_eq!(items[0].title, "Notes");
    assert!(items[0].score >= items[1].score + 1_900);
    assert_eq!(items[1].badge.as_deref(), Some("Active"));
    assert!(items[0].badge.is_none());
    assert_eq!(items[1].subtitle, "Safari · https://rock.example/a");
    assert_eq!(items[1].secondary_actions[0].kind, ActionKind::CopyText);
    assert_eq!(
        items[1].secondary_actions[1].target,
        "qr https://rock.example/a"
    );
    assert_eq!(
        items[1].secondary_actions[1].kind,
        ActionKind::CompleteQuery
    );
    assert_eq!(items[1].secondary_actions[2].kind, ActionKind::OpenUrl);
}

#[test]
fn query_filters_titles_and_global_keywords() {
    let host = host();
    let matched = query_with(&host, query(Some("tab"), "rock")).unwrap();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].title, "Rocket");
    assert_eq!(query_with(&host, query(None, "tabs")).unwrap().len(), 2);
    assert!(
        query_with(&host, query(None, "unrelated"))
            .unwrap()
            .is_empty()
    );
    assert!(query_with(&host, query(Some("bm"), "")).unwrap().is_empty());
    let mut dead = host;
    dead.canceled = true;
    assert!(
        query_with(&dead, query(Some("tab"), ""))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn focus_uses_host_and_rejects_bad_payloads() {
    let host = host();
    let items = query_with(&host, query(Some("tab"), "rock")).unwrap();
    let outcome = execute_with(&host, "focus", &items[0].primary_action.target).unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(outcome.toast.as_deref(), Some("Switched to Safari"));
    assert_eq!(
        host.focused.borrow().clone(),
        Some(("com.apple.Safari".into(), 1, 1))
    );
    assert!(execute_with(&host, "focus", "{}").is_err());
    assert!(
        execute_with(
            &host,
            "focus",
            "{\"browser\":\"com.apple.Safari\",\"window_index\":0,\"tab_index\":1}"
        )
        .is_err()
    );
    assert!(
        execute_with(&host, "copy", "x")
            .unwrap_err()
            .contains("unsupported")
    );
    let valid_payload = items[0].primary_action.target.clone();
    let mut dead = host;
    *dead.focused.borrow_mut() = None;
    dead.canceled = true;
    assert_eq!(
        execute_with(&dead, "focus", &valid_payload).unwrap_err(),
        "cancelled"
    );
    assert!(dead.focused.borrow().is_none());
}

#[test]
fn list_errors_surface_and_missing_context_still_ranks() {
    let mut host = host();
    host.tabs = Err("tabs unavailable".into());
    assert!(
        query_with(&host, query(Some("tab"), ""))
            .unwrap_err()
            .contains("unavailable")
    );
    host.tabs = Ok(vec![tab(
        "com.apple.Safari",
        "",
        "https://blank.test",
        false,
        3,
    )]);
    host.context_err = true;
    let items = query_with(&host, query(Some("tab"), "")).unwrap();
    assert_eq!(items[0].title, "https://blank.test");
    assert!(items[0].score < 2_000);
}

#[test]
fn deduplicates_canonical_tabs_validates_schemes_and_scores_multi_term_cjk() {
    use super::rank::{decode_focus, rank_tabs, sanitize_display};

    let tabs = vec![
        tab(
            "com.apple.Safari",
            "Pull Request #88 · 中文评审 🚀",
            "https://github.com/draki/spark/pull/88#discussion",
            false,
            1,
        ),
        tab(
            "com.google.Chrome",
            "Pull Request #88 · 中文评审 🚀",
            "HTTPS://GITHUB.COM:443/draki/spark/pull/88/",
            true,
            2,
        ),
        tab(
            "com.google.Chrome",
            "Settings",
            "chrome://settings",
            false,
            3,
        ),
    ];
    // Duplicate canonical URLs collapse to the frontmost active Chrome tab.
    let all = rank_tabs(&tabs, "", Some("com.google.Chrome"), 20);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].title, "Pull Request #88 · 中文评审 🚀");
    assert!(all[0].subtitle.starts_with("Chrome ·"));
    assert_eq!(all[0].badge.as_deref(), Some("Active"));

    // Non-http(s) tab (`chrome://settings`) can still be focused, without unsafe OpenUrl action.
    let settings = all
        .iter()
        .find(|i| i.title == "Settings")
        .expect("settings");
    assert!(settings.secondary_actions.is_empty());

    // Multi-term query across browser label ("chrome") and CJK title ("评审").
    let multi = rank_tabs(&tabs, "chrome 评审", None, 20);
    assert_eq!(multi.len(), 1);
    assert_eq!(multi[0].title, "Pull Request #88 · 中文评审 🚀");

    // Unsafe focus payloads (leading dash or control chars in browser id) are rejected.
    assert!(decode_focus(r#"{"browser":"-evil","window_index":1,"tab_index":1}"#).is_none());
    assert!(
        decode_focus("{\"browser\":\"bad\\u0000id\",\"window_index\":1,\"tab_index\":1}").is_none()
    );
    assert_eq!(sanitize_display("浏览器标签页🚀\n\t截断安全", 0), "");
    assert_eq!(
        sanitize_display("浏览器标签页🚀\n\t截断安全", 8),
        "浏览器标签页🚀…"
    );
    assert_eq!(
        sanitize_display("浏览器标签页🚀\n\t截断安全", 16),
        "浏览器标签页🚀 截断安全"
    );
    for cap in 0..=16 {
        let out = sanitize_display("浏览器标签页🚀\n\t截断安全", cap);
        assert!(out.chars().count() <= cap && !out.contains(['\n', '\t']));
    }
}
