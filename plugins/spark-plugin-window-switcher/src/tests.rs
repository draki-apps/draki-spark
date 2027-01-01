use spark_plugin_guest::{HostApi, QueryInput, SparkGuestPlugin, WindowInfo};
use std::cell::RefCell;

use super::{execute_with, query_with};

struct Host {
    windows: Result<Vec<WindowInfo>, String>,
    canceled: bool,
    focused: RefCell<Option<(u32, String, u32)>>,
    fail_focus: bool,
}

impl HostApi for Host {
    fn is_canceled(&self) -> bool {
        self.canceled
    }
    fn ax_list_windows(&self) -> Result<Vec<WindowInfo>, String> {
        self.windows.clone()
    }
    fn ax_focus_window(&self, pid: u32, title: &str, window_id: u32) -> Result<(), String> {
        if self.fail_focus {
            return Err("ax denied".into());
        }
        *self.focused.borrow_mut() = Some((pid, title.to_owned(), window_id));
        Ok(())
    }
}

fn win(pid: u32, id: u32, app: &str, title: &str, min: bool) -> WindowInfo {
    WindowInfo {
        pid,
        window_id: id,
        app_name: app.into(),
        bundle_id: String::new(),
        title: title.into(),
        minimized: min,
    }
}

fn q(terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: Some("win".into()),
        terms: terms.into(),
        limit: 10,
    }
}

fn host() -> Host {
    Host {
        windows: Ok(vec![
            win(1, 10, "Dock", "Dock", false),
            win(2, 20, "Safari", "Rocket Notes", false),
            win(3, 30, "Code", "main.rs", true),
            win(4, 40, "Mail", "Item-0", false),
            win(5, 50, "Finder", "menubar", false),
        ]),
        canceled: false,
        focused: RefCell::new(None),
        fail_focus: false,
    }
}

#[test]
fn manifest_is_macos_accessibility() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::WindowSwitcherPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("enabled_on = [\"macos\", \"windows\", \"linux\"]"));
    assert!(manifest.contains("ax:control"));
    assert!(manifest.contains("global = true"));
}

#[test]
fn browse_order_filters_chrome_and_search_ranks_titles() {
    let host = host();
    let items = query_with(&host, q("")).unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Rocket Notes", "main.rs"]
    );
    assert_eq!(items[0].score, 1_000_000);
    assert_eq!(items[1].badge.as_deref(), Some("Min"));
    assert!(items[1].subtitle.contains("Minimized"));
    let found = query_with(&host, q("main")).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title, "main.rs");
    assert!(query_with(&host, q("missing")).unwrap().is_empty());
}

#[test]
fn empty_list_hints_and_focus_reports_errors() {
    let mut host = host();
    host.windows = Ok(vec![win(1, 1, "Dock", "Dock", false)]);
    let items = query_with(&host, q("")).unwrap();
    assert_eq!(items[0].title, "No open windows");
    host.windows = Err("ax untrusted".into());
    assert!(query_with(&host, q("")).unwrap_err().contains("untrusted"));
    host.windows = Ok(vec![win(2, 20, "Safari", "Rocket Notes", false)]);
    let items = query_with(&host, q("rocket")).unwrap();
    let outcome = execute_with(&host, "focus", &items[0].primary_action.target).unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(
        host.focused.borrow().clone(),
        Some((2, "Rocket Notes".into(), 20))
    );
    assert!(execute_with(&host, "focus", "{}").is_err());
    assert!(
        execute_with(&host, "close", &items[0].primary_action.target)
            .unwrap_err()
            .contains("unsupported")
    );
    host.fail_focus = true;
    assert!(
        execute_with(&host, "focus", &items[0].primary_action.target)
            .unwrap_err()
            .contains("denied")
    );
    host.canceled = true;
    assert!(query_with(&host, q("")).unwrap().is_empty());
    assert!(execute_with(&host, "focus", "x").is_err());
}
