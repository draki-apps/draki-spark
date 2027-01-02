use spark_plugin_guest::{ActiveContext, HostApi, QueryInput, SparkGuestPlugin};
use std::cell::RefCell;

use super::{execute_with, query_with};

struct Host {
    os: String,
    pid: Option<u32>,
    canceled: bool,
    context_err: bool,
    applied: RefCell<Option<(u32, String)>>,
    fail_msg: Option<String>,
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
            os: self.os.clone(),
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
        if let Some(msg) = &self.fail_msg {
            return Err(msg.clone());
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
        os: "macos".into(),
        pid: Some(42),
        canceled: false,
        context_err: false,
        applied: RefCell::new(None),
        fail_msg: None,
    }
}

#[test]
fn manifest_lists_halves_quarters_thirds_center_maximize_and_displays() {
    let manifest = include_str!("../spark-plugin.toml");
    let info = super::WindowManagerPlugin::info();
    assert!(manifest.contains(&format!("id = \"{}\"", info.id)));
    assert!(manifest.contains("trigger = \"wm\""));
    assert!(manifest.contains("enabled_on = [\"macos\", \"windows\", \"linux\"]"));
    assert!(manifest.contains("ax:control"));
    let items = query_with(&host(), q(Some("wm"), "", 25)).unwrap();
    let action_ids: Vec<&str> = items
        .iter()
        .map(|item| item.primary_action.id.as_str())
        .collect();
    for expected_id in [
        "left-half",
        "right-half",
        "top-half",
        "bottom-half",
        "top-left",
        "top-right",
        "bottom-left",
        "bottom-right",
        "maximize",
        "almost-maximize",
        "center",
        "left-third",
        "center-third",
        "right-third",
        "left-two-thirds",
        "right-two-thirds",
        "next-display",
        "prev-display",
        "restore",
    ] {
        assert!(
            action_ids.contains(&expected_id),
            "missing preset `{expected_id}` in {action_ids:?}"
        );
    }

    let ax_settings = execute_with(&host(), "open-ax-settings", "").unwrap();
    assert!(ax_settings.close_launcher);
    assert_eq!(
        ax_settings.open_url.as_deref(),
        Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
    );
}

#[test]
fn short_aliases_and_cjk_exact_matches_rank_first() {
    let host = host();
    assert!(query_with(&host, q(None, "", 20)).unwrap().is_empty());
    assert!(
        query_with(&host, q(Some("win"), "left", 20))
            .unwrap()
            .is_empty()
    );

    let cases = [
        ("left", "left-half"),
        ("right", "right-half"),
        ("max", "maximize"),
        ("center", "center"),
        ("tl", "top-left"),
        ("tr", "top-right"),
        ("bl", "bottom-left"),
        ("br", "bottom-right"),
        ("l3", "left-third"),
        ("nd", "next-display"),
        ("左半屏", "left-half"),
        ("右下", "bottom-right"),
    ];
    for (alias, expected_id) in cases {
        let items = query_with(&host, q(Some("wm"), alias, 10)).unwrap();
        assert!(
            !items.is_empty(),
            "alias `{alias}` returned no window presets"
        );
        assert_eq!(
            items[0].primary_action.id, expected_id,
            "alias `{alias}` ranked `{}` instead of `{expected_id}`",
            items[0].primary_action.id
        );
        assert!(items[0].score > 1_000_000, "{alias}: {}", items[0].score);
    }

    let limited = query_with(&host, q(Some("wm"), "", 2)).unwrap();
    assert_eq!(limited.len(), 2);
    assert!(
        query_with(&host, q(Some("wm"), "zzzz", 20))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn apply_uses_frontmost_pid_and_surfaces_accessibility_and_wayland_hints() {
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
    missing.os = "linux".into();
    assert!(
        execute_with(&missing, "center", "")
            .unwrap_err()
            .contains("Wayland")
    );

    missing.os = "macos".into();
    missing.pid = Some(7);
    missing.context_err = true;
    assert!(execute_with(&missing, "center", "").is_err());
    missing.context_err = false;

    // Generic error passes through cleanly.
    missing.fail_msg = Some("unknown preset".into());
    assert!(
        execute_with(&missing, "center", "")
            .unwrap_err()
            .contains("unknown")
    );

    // macOS Accessibility untrusted surfaces System Settings Privacy hint.
    missing.fail_msg = Some("Untrusted".into());
    let ax_err = execute_with(&missing, "tl", "").unwrap_err();
    assert!(
        ax_err.contains("Accessibility permission required"),
        "{ax_err}"
    );
    assert!(ax_err.contains("Privacy & Security"), "{ax_err}");

    // Linux GNOME Wayland restriction surfaces extension / compositor hint.
    missing.os = "linux".into();
    missing.fail_msg =
        Some("GNOME Wayland restricts window tiling when org.gnome.Shell.Eval is disabled".into());
    let wl_err = execute_with(&missing, "br", "").unwrap_err();
    assert!(wl_err.contains("Wayland compositor restricts"), "{wl_err}");
    assert!(wl_err.contains("extension"), "{wl_err}");

    missing.canceled = true;
    assert!(
        query_with(&missing, q(Some("wm"), "", 5))
            .unwrap()
            .is_empty()
    );
    assert!(execute_with(&missing, "center", "").is_err());
}
