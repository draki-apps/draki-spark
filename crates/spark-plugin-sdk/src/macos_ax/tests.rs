use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind};

use super::{
    ACCESSIBILITY_SETTINGS_URL, AxCallError, MENU_WALK_TIMEOUT, UiNode,
    accessibility_permission_item, ax_error_message, pick_window_index, walk_expired,
};

#[test]
fn walk_expired_is_inclusive_and_handles_clock_skew() {
    let started = Instant::now();
    let now = started + MENU_WALK_TIMEOUT;
    assert!(walk_expired(started, MENU_WALK_TIMEOUT, now));
    assert!(!walk_expired(
        started,
        MENU_WALK_TIMEOUT + Duration::from_millis(1),
        now
    ));
    // Earlier `now` saturates to zero without underflow panic.
    assert!(!walk_expired(now, Duration::from_millis(1), started));
}

#[test]
fn ax_errors_name_the_action_trim_and_bound_utf8_details() {
    assert_eq!(
        ax_error_message(&AxCallError::Unsupported, "Focus"),
        "Focus is only supported on macOS"
    );
    assert!(
        ax_error_message(&AxCallError::Untrusted, "Focus").contains(ACCESSIBILITY_SETTINGS_URL)
    );
    assert_eq!(
        ax_error_message(&AxCallError::Failed("   ".to_owned()), "Press"),
        "Press failed"
    );
    assert_eq!(
        ax_error_message(&AxCallError::Failed("  busy  ".to_owned()), "Press"),
        "Press failed: busy"
    );

    let oversized_cjk = AxCallError::Failed("窗口无响应🚀".repeat(60));
    let rendered = ax_error_message(&oversized_cjk, "Focus");
    assert!(rendered.starts_with("Focus failed: 窗口无响应🚀"));
    assert!(rendered.ends_with('…'));
    assert!(oversized_cjk.to_string().ends_with('…'));
}

#[test]
fn permission_item_opens_accessibility_settings() {
    let item = accessibility_permission_item("menu-bar", "menu", "需要辅助功能权限");
    assert_eq!(item.title, "Grant Accessibility Permission");
    assert_eq!(item.subtitle, "需要辅助功能权限");
    assert_eq!(item.kind, ItemKind::SystemSetting);
    assert_eq!(item.icon_key, "menu");
    assert_eq!(item.id, "menu-bar:accessibility");
    match item.primary_action {
        ItemAction::OpenUrl { url } => assert_eq!(url, ACCESSIBILITY_SETTINGS_URL),
        other => panic!("unexpected action {other:?}"),
    }
}

#[test]
fn ui_node_starts_enabled() {
    let node = UiNode::new("AXMenuItem", "复制 ⌘C");
    assert_eq!(node.role, "AXMenuItem");
    assert_eq!(node.title, "复制 ⌘C");
    assert!(node.enabled);
    assert!(!node.separator);
    assert!(node.children.is_empty());
    assert_eq!(node.cmd_virtual_key, -1);
}

#[test]
fn pick_window_prefers_title_on_slices_and_owned_strings() {
    let titles = ["main.rs — spark", "README", "文档 — 笔记 🚀"];
    assert_eq!(pick_window_index(&titles, 0, "文档 — 笔记 🚀"), Some(2));
    assert_eq!(pick_window_index(&titles, 1, "README"), Some(1));
    assert_eq!(pick_window_index(&titles, 0, "missing"), Some(0));
    assert_eq!(pick_window_index(&["", ""], 3, ""), None);

    let owned = vec![
        String::new(),
        "  终端 — zsh  ".to_owned(),
        "浏览器".to_owned(),
    ];
    assert_eq!(pick_window_index(&owned, 0, "终端 — zsh"), Some(1));
    assert_eq!(pick_window_index(&owned, 0, "missing"), None);
    assert_eq!(pick_window_index(&owned, 2, ""), Some(2));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn non_macos_entry_points_are_unsupported() {
    use super::{
        PlatformAccess, collect_menu, copy_ax_app, copy_cg_windows, focus_window, platform_access,
        press_menu_path,
    };

    assert_eq!(platform_access(), PlatformAccess::Unsupported);
    assert!(copy_cg_windows().is_empty());
    let app = copy_ax_app(7);
    assert_eq!(app.pid, 7);
    assert!(app.app_name.is_empty());
    assert!(app.windows.is_empty());
    assert!(matches!(
        focus_window(1, 0, "Notes"),
        Err(AxCallError::Unsupported)
    ));
    assert!(matches!(collect_menu(1), Err(AxCallError::Unsupported)));
    assert!(matches!(
        press_menu_path(1, &[0]),
        Err(AxCallError::Unsupported)
    ));
}
