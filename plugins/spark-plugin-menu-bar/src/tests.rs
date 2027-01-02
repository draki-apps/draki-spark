use spark_plugin_guest::{ActiveContext, HostApi, QueryInput, SparkGuestPlugin};
use std::cell::RefCell;

use super::{execute_with, query_with};

struct Host {
    pid: Option<u32>,
    app: Option<String>,
    menu: Result<String, String>,
    canceled: bool,
    invoked: RefCell<Option<(u32, String)>>,
    fail_invoke: Option<String>,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: self.app.clone(),
            frontmost_bundle_id: None,
            frontmost_pid: self.pid,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/c".into(),
            cache_dir: "/k".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }
    fn ax_collect_menu_json(&self, _pid: u32) -> Result<String, String> {
        self.menu.clone()
    }
    fn ax_invoke_menu_json(&self, pid: u32, path_json: &str) -> Result<(), String> {
        if let Some(err) = &self.fail_invoke {
            return Err(err.clone());
        }
        *self.invoked.borrow_mut() = Some((pid, path_json.to_owned()));
        Ok(())
    }
}

fn q(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 20,
    }
}

fn menu() -> String {
    r#"{"timed_out":false,"root":{"role":"AXMenuBar","title":"","enabled":true,"children":[
        {"role":"AXMenuBarItem","title":"","enabled":true,"children":[]},
        {"role":"AXMenuBarItem","title":"File","enabled":true,"children":[
            {"role":"AXMenu","title":"File","children":[
                {"role":"AXMenuItem","title":"-","separator":true,"enabled":true,"children":[]},
                {"role":"AXMenuItem","title":"New Window","enabled":true,"cmd_char":"n","cmd_modifiers":0,"children":[]},
                {"role":"AXMenuItem","title":"Disabled","enabled":false,"children":[]}
            ]}
        ]},
        {"role":"AXMenuBarItem","title":"Edit","enabled":true,"children":[
            {"role":"AXMenu","title":"Edit","children":[
                {"role":"AXMenuItem","title":"Find","enabled":true,"children":[
                    {"role":"AXMenu","title":"Find","children":[
                        {"role":"AXMenuItem","title":"Find Next","enabled":true,"cmd_char":"g","cmd_modifiers":1,"children":[]}
                    ]}
                ]}
            ]}
        ]}
    ]}}"#.into()
}

fn host() -> Host {
    Host {
        pid: Some(77),
        app: Some("Safari".into()),
        menu: Ok(menu()),
        canceled: false,
        invoked: RefCell::new(None),
        fail_invoke: None,
    }
}

fn manifest_top_level_rhs<'a>(manifest: &'a str, target_key: &str) -> Option<&'a str> {
    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            break;
        }
        if let Some((key, rhs)) = line.split_once('=')
            && key.trim() == target_key
        {
            return Some(rhs.trim());
        }
    }
    None
}

#[test]
fn manifest_requires_the_menu_trigger_and_macos_only() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::MenuBarPlugin::info();
    let parsed_id: String =
        serde_json::from_str(manifest_top_level_rhs(manifest, "id").expect("id")).expect("id str");
    let parsed_global: bool =
        serde_json::from_str(manifest_top_level_rhs(manifest, "global").expect("global"))
            .expect("global bool");
    let parsed_enabled_on: Vec<String> =
        serde_json::from_str(manifest_top_level_rhs(manifest, "enabled_on").expect("enabled_on"))
            .expect("enabled_on array");

    assert_eq!(parsed_id, "menu-bar");
    assert!(!parsed_global);
    assert_eq!(parsed_enabled_on, vec!["macos".to_owned()]);
    assert_eq!(info.default_trigger, "menu");
    assert!(query_with(&host(), q(None, "new")).unwrap().is_empty());
}

#[test]
fn flattens_paths_shortcuts_and_fuzzy_ranks() {
    let items = query_with(&host(), q(Some("menu"), "")).unwrap();
    let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
    assert!(titles.iter().any(|title| title.contains("New Window")));
    assert!(titles.iter().any(|title| title.contains("Find Next")));
    assert!(!titles.iter().any(|title| title.contains("Disabled")));
    let new_window = items
        .iter()
        .find(|item| item.title.contains("New Window"))
        .unwrap();
    assert_eq!(new_window.badge.as_deref(), Some("⌘N"));
    assert_eq!(new_window.subtitle, "Safari");
    assert!(new_window.primary_action.target.contains("[1,0,1]"));
    let found = query_with(&host(), q(Some("menu"), "find next")).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found[0].title.contains("Find Next"));
    assert_eq!(found[0].badge.as_deref(), Some("⌘⇧G"));
}

#[test]
fn multi_term_breadcrumb_scoring_matches_non_adjacent_segments_and_truncates_utf8_safely() {
    let mut host = host();
    let long_cjk = format!(
        "最近打开的文档：{}",
        "跨平台极速桌面启动器架构设计说明".repeat(8)
    );
    host.menu = Ok(format!(
        r#"{{"timed_out":false,"root":{{"role":"AXMenuBar","title":"","enabled":true,"children":[
            {{"role":"AXMenuBarItem","title":"View","enabled":true,"children":[
                {{"role":"AXMenu","title":"View","children":[
                    {{"role":"AXMenuItem","title":"Developer","enabled":true,"children":[
                        {{"role":"AXMenu","title":"Developer","children":[
                            {{"role":"AXMenuItem","title":"JavaScript Console","enabled":true,"children":[]}},
                            {{"role":"AXMenuItem","title":"View Source","enabled":true,"children":[]}}
                        ]}}
                    ]}}
                ]}}
            ]}},
            {{"role":"AXMenuBarItem","title":"文件","enabled":true,"children":[
                {{"role":"AXMenu","title":"文件","children":[
                    {{"role":"AXMenuItem","title":"{long_cjk}","enabled":true,"children":[]}}
                ]}}
            ]}}
        ]}}}}"#
    ));

    // Non-adjacent breadcrumb segments ("view console", "view > jsc") resolve cleanly.
    let console = query_with(&host, q(Some("menu"), "view console")).unwrap();
    assert_eq!(
        console[0].title,
        "View \u{203A} Developer \u{203A} JavaScript Console"
    );

    let acronym = query_with(&host, q(Some("menu"), "view > jsc")).unwrap();
    assert_eq!(
        acronym[0].title,
        "View \u{203A} Developer \u{203A} JavaScript Console"
    );

    // CJK multi-segment query + UTF-8 safe truncation on oversized menu item title.
    let cjk = query_with(&host, q(Some("menu"), "文件 启动器")).unwrap();
    assert_eq!(cjk.len(), 1);
    assert!(cjk[0].title.starts_with("文件 \u{203A} 最近打开的文档："));
    assert!(cjk[0].title.ends_with('…'));
    assert!(cjk[0].title.chars().count() <= 120);
}

#[test]
fn missing_pid_timeout_and_invoke_errors() {
    let mut host = host();
    host.pid = None;
    assert_eq!(
        query_with(&host, q(Some("menu"), "")).unwrap()[0].title,
        "No frontmost app captured"
    );
    host.pid = Some(77);
    host.menu = Ok(r#"{"timed_out":true,"root":{"role":"AXMenuBar","children":[]}}"#.into());
    assert_eq!(
        query_with(&host, q(Some("menu"), "")).unwrap()[0].title,
        "Menu lookup timed out"
    );
    host.menu = Err("ax failed".into());
    assert!(query_with(&host, q(Some("menu"), "")).is_err());
    host.menu = Ok("{".into());
    assert!(query_with(&host, q(Some("menu"), "")).is_err());
    host.menu = Ok(menu());
    let item = query_with(&host, q(Some("menu"), "new window")).unwrap();
    let outcome = execute_with(&host, "press", &item[0].primary_action.target).unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(
        host.invoked
            .borrow()
            .as_ref()
            .map(|(pid, path)| (*pid, path.as_str())),
        Some((77, "[1,0,1]"))
    );
    for bad_payload in [
        "{}",
        r#"{"pid":0,"path":"[1,0,1]"}"#,
        r#"{"pid":77,"path":"[]"}"#,
        r#"{"pid":77,"path":"[1,0,1,0,1,0]"}"#,
    ] {
        let err = execute_with(&host, "press", bad_payload).unwrap_err();
        assert!(
            err.contains("invalid menu path"),
            "expected invalid menu path for {bad_payload}, got `{err}`"
        );
    }
    host.fail_invoke = Some("ax press denied".into());
    let invoke_err = execute_with(&host, "press", &item[0].primary_action.target).unwrap_err();
    assert!(invoke_err.contains("ax press denied"), "{invoke_err}");
    host.fail_invoke = None;
    assert!(
        execute_with(&host, "copy", &item[0].primary_action.target)
            .unwrap_err()
            .contains("unsupported")
    );
    host.canceled = true;
    assert!(execute_with(&host, "press", &item[0].primary_action.target).is_err());
}
