//! Hermetic cross-OS hardening tests for Accessibility tree bounds, UTF-8/CJK truncation,
//! subprocess pipe-leak timeouts, symlink/NUL guards, and window list caps.

use std::ffi::OsStr;
#[cfg(unix)]
use std::sync::RwLock;
#[cfg(unix)]
use std::time::{Duration, Instant};

use spark_core::bdd_fixture::{BddFixture, FixtureMenuItem, FixtureWindow, with_test_fixture};
use spark_plugin_sdk::macos_ax::{MENU_MAX_DEPTH, MENU_MAX_NODES, MenuCollect, UiNode};

use crate::platform::linux_gnome::parse_gnome_windows_json;
use crate::platform::linux_x11::parse_wmctrl_lpg;
#[cfg(unix)]
use crate::platform::subprocess::{ToolAvailabilityCache, run_cmd_bounded};
use crate::sanitize::{
    MAX_AX_TITLE_CHARS, MAX_LISTED_WINDOWS, MAX_MENU_CHILDREN_PER_NODE, MAX_MENU_PATH_JSON_BYTES,
    bound_menu_collect, is_usable_display_env, safe_exe_filename, sanitize_ax_text,
};
use crate::{WindowInfo, collect_app_menu_bar, list_windows, menu_path_from_json, rank_windows};

fn count_tree_nodes(node: &UiNode) -> usize {
    1 + node.children.iter().map(count_tree_nodes).sum::<usize>()
}

fn max_tree_depth(node: &UiNode) -> usize {
    node.children
        .iter()
        .map(|child| 1 + max_tree_depth(child))
        .max()
        .unwrap_or(0)
}

#[test]
fn sanitize_ax_text_truncates_cjk_and_emoji_cleanly_and_strips_controls() {
    let raw = format!(
        "  \0\x1b\r\n日本語タイトル\t🚀✨\x07\n{}  ",
        "中文".repeat(400)
    );
    let clean = sanitize_ax_text(&raw, MAX_AX_TITLE_CHARS);
    assert_eq!(clean.chars().count(), MAX_AX_TITLE_CHARS);
    assert!(clean.starts_with("日本語タイトル 🚀✨ 中文"));
    assert!(!clean.contains('\0'));
    assert!(!clean.contains('\n'));
    assert!(!clean.contains('\r'));
    assert!(!clean.contains('\t'));
    assert!(!clean.chars().any(char::is_control));

    assert_eq!(sanitize_ax_text(" \0\r\n\t ", 64), "");
    assert_eq!(sanitize_ax_text("hello", 0), "");
    assert_eq!(sanitize_ax_text("👩‍💻家庭文档", 4), "👩‍💻家");
}

#[test]
fn safe_exe_filename_strips_directory_components_and_deleted_suffix() {
    assert_eq!(
        safe_exe_filename(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
        "msedge.exe"
    );
    assert_eq!(
        safe_exe_filename("/opt/local/apps/firefox-esr (deleted)"),
        "firefox-esr"
    );
    assert_eq!(
        safe_exe_filename("com.google.Chrome\0\n"),
        "com.google.Chrome"
    );
    assert_eq!(safe_exe_filename("///"), "");
    assert_eq!(safe_exe_filename(r"\\\"), "");
}

#[test]
fn bound_menu_collect_clamps_depth_total_nodes_fanout_and_oversized_strings() {
    // 1. Deep linear chain of depth 12 -> clamped to MENU_MAX_DEPTH (5).
    let mut chain = UiNode::new("AXMenuItem", &"深层菜单🚀".repeat(200));
    for level in (0..12).rev() {
        let mut parent = UiNode::new(
            if level == 0 {
                "AXMenuBarItem"
            } else {
                "AXMenuItem"
            },
            &format!("Level\0{level}"),
        );
        parent.children.push(chain);
        chain = parent;
    }
    let mut deep_root = UiNode::new("AXMenuBar", "");
    deep_root.children.push(chain);
    let clamped_deep = bound_menu_collect(MenuCollect {
        root: deep_root,
        timed_out: false,
        hit_node_limit: false,
    });
    assert!(clamped_deep.hit_node_limit);
    assert_eq!(max_tree_depth(&clamped_deep.root), MENU_MAX_DEPTH);
    assert!(!clamped_deep.root.children[0].title.contains('\0'));

    // 2. Excess fanout (> MAX_MENU_CHILDREN_PER_NODE) and total nodes (> MENU_MAX_NODES).
    let mut wide_root = UiNode::new("AXMenuBar", "");
    for top in 0..10 {
        let mut bar_item = UiNode::new("AXMenuBarItem", &format!("Menu {top}"));
        for sub in 0..(MAX_MENU_CHILDREN_PER_NODE + 40) {
            let mut item = UiNode::new("AXMenuItem", &format!("Action {sub}\nLine2"));
            item.cmd_char = "⌘".repeat(40);
            bar_item.children.push(item);
        }
        wide_root.children.push(bar_item);
    }
    let clamped_wide = bound_menu_collect(MenuCollect {
        root: wide_root,
        timed_out: false,
        hit_node_limit: false,
    });
    assert!(clamped_wide.hit_node_limit);
    assert!(count_tree_nodes(&clamped_wide.root) <= MENU_MAX_NODES);
    assert!(clamped_wide.root.children[0].children.len() <= MAX_MENU_CHILDREN_PER_NODE);
    assert!(
        clamped_wide.root.children[0].children[0]
            .cmd_char
            .chars()
            .count()
            <= 16
    );
}

#[test]
fn bdd_fixture_enforces_menu_depth_node_bounds_and_window_count_caps() {
    let deep_path: Vec<String> = (0..12).map(|i| format!("Seg{i}")).collect();
    let mut menus = vec![FixtureMenuItem {
        path: deep_path,
        shortcut: Some("Cmd+K".to_owned()),
        enabled: true,
    }];
    for idx in 0..(MENU_MAX_NODES + 50) {
        menus.push(FixtureMenuItem {
            path: vec![format!("Top{}", idx % 8), format!("Item{idx}")],
            shortcut: None,
            enabled: true,
        });
    }

    let windows: Vec<FixtureWindow> = (0..(MAX_LISTED_WINDOWS + 60))
        .map(|i| FixtureWindow {
            window_id: (i + 1) as u32,
            pid: 1000 + (i as i32 % 5),
            app_name: format!("App\0{i}"),
            bundle_id: "org.example.app".to_owned(),
            title: format!("窗口🚀-{i}-{}", "长".repeat(600)),
            minimized: false,
            focused: i == 0,
        })
        .collect();

    let fixture = BddFixture {
        ax_windows: Some(windows),
        ax_menus: Some(menus),
        ..BddFixture::default()
    };

    with_test_fixture(fixture, || {
        let listed = list_windows().expect("fixture windows");
        assert_eq!(listed.len(), MAX_LISTED_WINDOWS);
        assert_eq!(listed[0].title.chars().count(), MAX_AX_TITLE_CHARS);
        assert!(!listed[0].app_name.contains('\0'));

        let collected = collect_app_menu_bar(1000).expect("fixture menus");
        assert!(collected.hit_node_limit);
        assert!(max_tree_depth(&collected.root) <= MENU_MAX_DEPTH);
        assert!(count_tree_nodes(&collected.root) <= MENU_MAX_NODES);
    });
}

#[test]
fn menu_path_json_rejects_oversized_nul_and_out_of_range_indices() {
    let oversized = format!("[{}]", "0,".repeat(MAX_MENU_PATH_JSON_BYTES));
    assert!(menu_path_from_json(&oversized).is_err());
    assert!(menu_path_from_json("[0, 1]\0").is_err());
    assert!(menu_path_from_json("[0, 9999]").is_err());
    assert_eq!(menu_path_from_json("[0, 3]").expect("valid"), vec![0, 3]);
}

#[test]
fn gnome_and_x11_parsers_cap_window_counts_and_display_env_rejects_whitespace_or_nul() {
    assert!(!is_usable_display_env(None));
    assert!(!is_usable_display_env(Some(OsStr::new(""))));
    assert!(!is_usable_display_env(Some(OsStr::new("   \t "))));
    assert!(!is_usable_display_env(Some(OsStr::new(":0\0evil"))));
    assert!(is_usable_display_env(Some(OsStr::new(":0"))));
    assert!(is_usable_display_env(Some(OsStr::new("wayland-0"))));

    let mut gnome_entries = Vec::new();
    let mut wmctrl_lines = String::new();
    for i in 1..=(MAX_LISTED_WINDOWS + 40) {
        gnome_entries.push(format!(
            r#"{{"id":{i},"pid":500,"title":"Win {i}","wm_class":"Code","app_name":"Code","app_id":"code.desktop","minimized":false}}"#
        ));
        wmctrl_lines.push_str(&format!("0x{i:08x} 0 500 0 0 800 600 host Window {i}\n"));
    }
    let gnome_json = format!("[{}]", gnome_entries.join(","));
    assert_eq!(
        parse_gnome_windows_json(&gnome_json, 9999, &[]).len(),
        MAX_LISTED_WINDOWS
    );
    assert_eq!(parse_wmctrl_lpg(&wmctrl_lines).len(), MAX_LISTED_WINDOWS);

    // Unicode case-insensitive ranking matches accented Latin as well as CJK.
    let accent = vec![WindowInfo {
        app_name: "Éditeur".into(),
        title: "CAFÉ — Résumé".into(),
        pid: 77,
        bundle_id: "org.example.editeur".into(),
        window_id: 1,
        ax_index: 0,
        minimized: false,
    }];
    assert_eq!(rank_windows(&accent, "café").len(), 1);
    assert_eq!(rank_windows(&accent, "éditeur").len(), 1);
}

#[cfg(unix)]
#[test]
fn subprocess_runner_rejects_nul_symlinks_and_never_hangs_on_grandchild_pipe_leak() {
    use std::os::unix::fs::symlink;

    let cache = RwLock::new(ToolAvailabilityCache::new(Duration::from_secs(30)));
    assert!(run_cmd_bounded("", &[], Duration::from_millis(100), 128, &cache).is_none());
    assert!(run_cmd_bounded("sh\0evil", &[], Duration::from_millis(100), 128, &cache).is_none());
    assert!(
        run_cmd_bounded(
            "sh",
            &["-c", "echo\0bad"],
            Duration::from_millis(100),
            128,
            &cache
        )
        .is_none()
    );

    // Explicit path pointing to a symlink must be rejected before spawn.
    let tmp = std::env::temp_dir().join(format!(
        "spark-ax-symlink-test-{}-{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos()
    ));
    let _ = std::fs::remove_file(&tmp);
    symlink("/bin/sh", &tmp).expect("create sh symlink");
    let sym_str = tmp.to_string_lossy().into_owned();
    let sym_res = run_cmd_bounded(
        &sym_str,
        &["-c", "printf 'blocked'"],
        Duration::from_secs(1),
        128,
        &cache,
    );
    let _ = std::fs::remove_file(&tmp);
    assert!(sym_res.is_none(), "symlinked binary path must be rejected");

    // Grandchild inherits stdout FD and sleeps for 10s while parent hangs and is killed at 50ms:
    // run_cmd_bounded MUST return promptly without blocking on `reader.join()`.
    let started = Instant::now();
    let leaked = run_cmd_bounded(
        "sh",
        &["-c", "(sleep 5) & sleep 5"],
        Duration::from_millis(50),
        1024,
        &cache,
    );
    assert!(leaked.is_none());
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "grandchild FD inheritance stalled runner: {:?}",
        started.elapsed()
    );
}
