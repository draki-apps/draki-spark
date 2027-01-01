use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind};

use super::{
    ACCESSIBILITY_SETTINGS_URL, AxCallError, UiNode, accessibility_permission_item,
    ax_error_message, pick_window_index, walk_expired,
};

#[test]
fn walk_expired_is_inclusive() {
    let started = Instant::now();
    let now = started + Duration::from_millis(250);
    assert!(walk_expired(started, Duration::from_millis(250), now));
    assert!(!walk_expired(started, Duration::from_millis(251), now));
}

#[test]
fn ax_errors_name_the_action() {
    assert_eq!(
        ax_error_message(&AxCallError::Unsupported, "Focus"),
        "Focus is only supported on macOS"
    );
    assert!(
        ax_error_message(&AxCallError::Untrusted, "Focus").contains(ACCESSIBILITY_SETTINGS_URL)
    );
    assert_eq!(
        ax_error_message(&AxCallError::Failed(String::new()), "Press"),
        "Press failed"
    );
    assert_eq!(
        ax_error_message(&AxCallError::Failed("busy".to_owned()), "Press"),
        "Press failed: busy"
    );
}

#[test]
fn permission_item_opens_accessibility_settings() {
    let item = accessibility_permission_item("menu-bar", "menu", "needed");
    assert_eq!(item.title, "Grant Accessibility Permission");
    assert_eq!(item.subtitle, "needed");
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
    let node = UiNode::new("AXMenuItem", "Copy");
    assert_eq!(node.role, "AXMenuItem");
    assert_eq!(node.title, "Copy");
    assert!(node.enabled);
    assert!(!node.separator);
    assert!(node.children.is_empty());
    assert_eq!(node.cmd_virtual_key, -1);
}

#[test]
fn pick_window_prefers_title_when_indices_shift() {
    let titles = ["main.rs — spark", "README", "fastnet — notes"];
    assert_eq!(pick_window_index(&titles, 0, "fastnet — notes"), Some(2));
    assert_eq!(pick_window_index(&titles, 1, "README"), Some(1));
    assert_eq!(pick_window_index(&titles, 0, "missing"), Some(0));
    assert_eq!(pick_window_index(&["", ""], 3, ""), None);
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
