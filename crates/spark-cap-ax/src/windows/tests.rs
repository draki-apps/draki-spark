use std::collections::HashMap;

use spark_plugin_sdk::macos_ax::{AxApp, AxWindow};

use super::filter::{
    assemble, is_decoration_title, is_own_process, is_system_chrome, resolve_focus,
};
use super::rank_windows;
use crate::WindowInfo;
use crate::types::CgRecord;

fn cg(
    window_id: u32,
    pid: i32,
    owner: &str,
    title: &str,
    layer: i32,
    onscreen: bool,
    alpha: f64,
) -> CgRecord {
    CgRecord {
        window_id,
        pid,
        owner: owner.to_owned(),
        title: title.to_owned(),
        layer,
        onscreen,
        alpha,
    }
}

fn ax(pid: i32, app: &str, windows: Vec<AxWindow>) -> AxApp {
    AxApp {
        pid,
        app_name: app.to_owned(),
        windows,
    }
}

fn ax_window(title: &str, minimized: bool) -> AxWindow {
    AxWindow {
        title: title.to_owned(),
        minimized,
        subrole: String::new(),
    }
}

#[test]
fn filters_chrome_decorations_and_keeps_focusable_windows() {
    let cg_windows = vec![
        cg(1, 42, "draki-spark", "Draki Spark", 0, true, 1.0),
        cg(2, 7, "Spark", "Inbox", 0, true, 1.0),
        cg(3, 8, "Window Server", "Item-0", 0, true, 1.0),
        cg(4, 9, "Dock", "", 0, true, 1.0),
        cg(5, 10, "Code", "", 0, true, 1.0),
        cg(6, 10, "Code", "Menubar", 0, true, 1.0),
        cg(7, 11, "Notes", "Floating", 3, true, 1.0),
        cg(8, 12, "Ghost", "Hidden", 0, true, 0.0),
        cg(9, 13, "Safari", "  ", 0, false, 1.0),
    ];
    let ax_apps = vec![ax(
        10,
        "Code",
        vec![
            ax_window("", false),
            ax_window("fastnet — notes", false),
            AxWindow {
                title: "panel".to_owned(),
                minimized: false,
                subrole: "AXDecorative".to_owned(),
            },
            ax_window("Item-0", true),
        ],
    )];
    let mut bundles = HashMap::new();
    bundles.insert(7, "com.example.spark".to_owned());
    bundles.insert(10, "com.microsoft.VSCode".to_owned());
    let rows = assemble(&cg_windows, &ax_apps, &bundles, 42, &["draki-spark"]);
    assert_eq!(
        rows.iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["Inbox", "fastnet — notes"]
    );
    assert_eq!(rows[0].pid, 7);
    assert_eq!(rows[0].window_id, 2);
    assert_eq!(rows[0].bundle_id, "com.example.spark");
    assert!(!rows[0].minimized);
    assert_eq!(rows[1].ax_index, 1);
    assert_eq!(rows[1].bundle_id, "com.microsoft.VSCode");
    assert!(is_system_chrome("dock"));
    assert!(is_decoration_title(" MenuBar "));
    assert!(is_own_process(9, "Draki-Spark", 1, &["draki-spark"]));
    assert!(!is_own_process(9, "Code", 1, &["draki-spark"]));
}

#[test]
fn focus_prefers_window_id_then_title_then_index() {
    let rows = vec![
        WindowInfo {
            app_name: "Code".to_owned(),
            title: "main.rs".to_owned(),
            pid: 10,
            bundle_id: "com.microsoft.VSCode".to_owned(),
            window_id: 40,
            ax_index: 0,
            minimized: false,
        },
        WindowInfo {
            app_name: "Code".to_owned(),
            title: "fastnet — notes".to_owned(),
            pid: 10,
            bundle_id: "com.microsoft.VSCode".to_owned(),
            window_id: 41,
            ax_index: 1,
            minimized: false,
        },
    ];
    assert_eq!(
        resolve_focus(&rows, 10, "ignored", 41),
        Some((1, "ignored".to_owned()))
    );
    assert_eq!(
        resolve_focus(&rows, 10, "fastnet — notes", 0),
        Some((1, "fastnet — notes".to_owned()))
    );
    assert_eq!(
        resolve_focus(&rows, 10, "", 0),
        Some((0, "main.rs".to_owned()))
    );
    assert!(resolve_focus(&rows, 99, "main.rs", 40).is_none());
}

#[test]
fn rank_matches_title_app_and_bundle_then_keeps_order() {
    let rows = vec![
        WindowInfo {
            app_name: "Code".to_owned(),
            title: "main.rs — spark".to_owned(),
            pid: 10,
            bundle_id: "com.microsoft.VSCode".to_owned(),
            window_id: 1,
            ax_index: 0,
            minimized: false,
        },
        WindowInfo {
            app_name: "Code".to_owned(),
            title: "fastnet — notes".to_owned(),
            pid: 10,
            bundle_id: "com.microsoft.VSCode".to_owned(),
            window_id: 2,
            ax_index: 1,
            minimized: false,
        },
        WindowInfo {
            app_name: "Safari".to_owned(),
            title: "Apple".to_owned(),
            pid: 11,
            bundle_id: "com.apple.Safari".to_owned(),
            window_id: 3,
            ax_index: 0,
            minimized: true,
        },
    ];
    let hits = rank_windows(&rows, "fastnet");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "fastnet — notes");
    let by_app = rank_windows(&rows, "code");
    assert_eq!(by_app.len(), 2);
    assert!(by_app.iter().all(|row| row.app_name == "Code"));
    let by_bundle = rank_windows(&rows, "safari");
    assert_eq!(by_bundle.len(), 1);
    assert!(by_bundle[0].minimized);
    assert_eq!(
        rank_windows(&rows, "")
            .iter()
            .map(|row| row.title.as_str())
            .collect::<Vec<_>>(),
        ["main.rs — spark", "fastnet — notes", "Apple"]
    );
    assert!(rank_windows(&rows, "missing").is_empty());
}
