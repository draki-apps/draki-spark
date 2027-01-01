use spark_plugin_guest::{ActiveContext, HostApi, QueryInput, SparkGuestPlugin};
use std::cell::RefCell;

use super::{execute_with, query_with};

struct Host {
    pid: Option<u32>,
    canceled: bool,
    context_err: bool,
    applied: RefCell<Option<(u32, String)>>,
    fail: bool,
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
    fn ax_apply_preset(&self, pid: u32, preset: &str) -> Result<(), String> {
        if self.fail {
            return Err("unknown preset".into());
        }
        *self.applied.borrow_mut() = Some((pid, preset.to_owned()));
        Ok(())
    }
}

fn q(trigger: Option<&str>, terms: &str, limit: u32) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit,
    }
}

fn host() -> Host {
    Host {
        pid: Some(42),
        canceled: false,
        context_err: false,
        applied: RefCell::new(None),
        fail: false,
    }
}

#[test]
fn manifest_lists_the_requested_presets() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::WindowManagerPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("trigger = \"wm\""));
    assert!(manifest.contains("enabled_on = [\"macos\", \"windows\", \"linux\"]"));
    assert!(manifest.contains("ax:control"));
    let titles = query_with(&host(), q(Some("wm"), "", 20)).unwrap();
    let joined = titles
        .iter()
        .map(|item| item.title.clone())
        .collect::<Vec<_>>()
        .join("\n");
    for expected in [
        "Left Half",
        "Right Half",
        "Top Half",
        "Bottom Half",
        "Maximize",
        "Almost Maximize",
        "Center",
        "Third",
        "Next Display",
        "Previous Display",
    ] {
        assert!(joined.contains(expected), "{expected}");
    }
}

#[test]
fn exact_alias_outranks_and_untriggered_empty_hides() {
    let host = host();
    assert!(query_with(&host, q(None, "", 20)).unwrap().is_empty());
    assert!(
        query_with(&host, q(Some("win"), "left", 20))
            .unwrap()
            .is_empty()
    );
    let items = query_with(&host, q(None, "左半屏", 20)).unwrap();
    assert!(items[0].title.starts_with("Left Half"));
    assert!(items[0].score > 1_000_000);
    let limited = query_with(&host, q(Some("wm"), "", 2)).unwrap();
    assert_eq!(limited.len(), 2);
    assert!(
        query_with(&host, q(Some("wm"), "zzzz", 20))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn apply_uses_frontmost_pid_and_surfaces_errors() {
    let host = host();
    let items = query_with(&host, q(Some("wm"), "next display", 5)).unwrap();
    let outcome = execute_with(&host, &items[0].primary_action.id, "").unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Moved window to Next Display")
    );
    assert_eq!(
        host.applied.borrow().clone(),
        Some((42, "next-display".into()))
    );
    assert!(execute_with(&host, "nope", "").is_err());
    let mut missing = host;
    missing.pid = None;
    assert!(
        execute_with(&missing, "center", "")
            .unwrap_err()
            .contains("frontmost")
    );
    missing.pid = Some(7);
    missing.context_err = true;
    assert!(execute_with(&missing, "center", "").is_err());
    missing.context_err = false;
    missing.fail = true;
    assert!(
        execute_with(&missing, "center", "")
            .unwrap_err()
            .contains("unknown")
    );
    missing.canceled = true;
    assert!(
        query_with(&missing, q(Some("wm"), "", 5))
            .unwrap()
            .is_empty()
    );
    assert!(execute_with(&missing, "center", "").is_err());
}
