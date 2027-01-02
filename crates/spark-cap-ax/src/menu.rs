//! Menu bar collection and invocation.
//!
//! [`spark_plugin_sdk::macos_ax::collect_menu`] stops at
//! [`spark_plugin_sdk::macos_ax::MENU_WALK_TIMEOUT`], [`MENU_MAX_DEPTH`](spark_plugin_sdk::macos_ax::MENU_MAX_DEPTH),
//! and [`MENU_MAX_NODES`](spark_plugin_sdk::macos_ax::MENU_MAX_NODES), and [`crate::sanitize::bound_menu_collect`]
//! enforces hard tree depth, node, fanout, and UTF-8 string truncation limits on every path.

use std::time::Duration;

use spark_plugin_sdk::macos_ax::{
    self, AxCallError, MenuCollect, PlatformAccess, ax_error_message, platform_access,
};

use crate::sanitize::{
    MAX_AX_TITLE_CHARS, MAX_MENU_CHILD_INDEX, MAX_MENU_PATH_JSON_BYTES, bound_menu_collect,
    sanitize_ax_text,
};
use crate::task::{blocking_within, clarify};

const MENU_CAP: Duration = Duration::from_millis(900);

pub fn collect_app_menu_bar(pid: i32) -> Result<MenuCollect, AxCallError> {
    if pid <= 0 {
        return Err(menu_failed("Menu lookup", "invalid application"));
    }
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if let Some(items) = fixture.ax_menus() {
            return Ok(crate::fixture::build_menu_collect(&items));
        }
    }
    match platform_access() {
        PlatformAccess::Unsupported => Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => Err(AxCallError::Untrusted),
        PlatformAccess::Ready => macos_ax::collect_menu(pid)
            .map(bound_menu_collect)
            .map_err(|err| clarify(err, "Menu lookup")),
    }
}

pub async fn collect_app_menu_bar_async(pid: i32) -> Result<MenuCollect, AxCallError> {
    blocking_within(MENU_CAP, move || collect_app_menu_bar(pid)).await
}

pub fn invoke_menu_path(pid: i32, path: &[usize]) -> Result<String, AxCallError> {
    validate_menu_path(path)?;
    if pid <= 0 {
        return Err(menu_failed("Menu command", "invalid application"));
    }
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if let Some(items) = fixture.ax_menus() {
            let collected = crate::fixture::build_menu_collect(&items);
            let (title, title_path) = crate::fixture::resolve_menu_target(&collected.root, path)
                .map_err(|detail| menu_failed("Menu command", &detail))?;
            fixture.record_menu_invocation(pid, path.to_vec(), title_path);
            return Ok(sanitize_ax_text(&title, MAX_AX_TITLE_CHARS));
        }
    }
    match platform_access() {
        PlatformAccess::Unsupported => Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => Err(AxCallError::Untrusted),
        PlatformAccess::Ready => macos_ax::press_menu_path(pid, path)
            .map(|title| {
                let clean = sanitize_ax_text(&title, MAX_AX_TITLE_CHARS);
                if clean.is_empty() {
                    "menu command".to_owned()
                } else {
                    clean
                }
            })
            .map_err(|err| clarify(err, "Menu command")),
    }
}

pub async fn invoke_menu_path_async(pid: i32, path: Vec<usize>) -> Result<String, AxCallError> {
    blocking_within(MENU_CAP, move || invoke_menu_path(pid, &path)).await
}

pub fn invoke_menu_path_json(pid: i32, path_json: &str) -> Result<String, AxCallError> {
    let path = menu_path_from_json(path_json)?;
    invoke_menu_path(pid, &path)
}

pub fn menu_path_from_json(path_json: &str) -> Result<Vec<usize>, AxCallError> {
    if path_json.len() > MAX_MENU_PATH_JSON_BYTES || path_json.contains('\0') {
        return Err(menu_failed(
            "Menu command",
            "menu path payload is invalid or oversized",
        ));
    }
    let path: Vec<usize> = serde_json::from_str(path_json)
        .map_err(|err| menu_failed("Menu command", &err.to_string()))?;
    validate_menu_path(&path)?;
    Ok(path)
}

fn validate_menu_path(path: &[usize]) -> Result<(), AxCallError> {
    if path.is_empty() || path.len() > macos_ax::MENU_MAX_DEPTH {
        return Err(menu_failed(
            "Menu command",
            "menu path is empty or deeper than the walk limit",
        ));
    }
    if path.iter().any(|&idx| idx >= MAX_MENU_CHILD_INDEX) {
        return Err(menu_failed(
            "Menu command",
            "menu item index exceeds the walk limit",
        ));
    }
    Ok(())
}

fn menu_failed(action: &str, detail: &str) -> AxCallError {
    AxCallError::Failed(ax_error_message(
        &AxCallError::Failed(detail.to_owned()),
        action,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_deep_menu_paths() {
        let empty = invoke_menu_path(1, &[]).unwrap_err();
        assert!(matches!(empty, AxCallError::Failed(message) if message.contains("walk limit")));
        let deep = invoke_menu_path(1, &[0, 1, 2, 3, 4, 5]).unwrap_err();
        assert!(matches!(deep, AxCallError::Failed(message) if message.contains("walk limit")));
        let wide = invoke_menu_path(1, &[0, MAX_MENU_CHILD_INDEX]).unwrap_err();
        assert!(matches!(wide, AxCallError::Failed(message) if message.contains("walk limit")));
        assert_eq!(menu_path_from_json("[1, 2, 3]").unwrap(), vec![1, 2, 3]);
        assert!(menu_path_from_json("{\"no\":1}").is_err());
        assert!(menu_path_from_json("[1]\0").is_err());
        let invalid = collect_app_menu_bar(0).unwrap_err();
        assert!(matches!(invalid, AxCallError::Failed(message) if message.contains("invalid")));
    }

    #[test]
    fn messages_name_the_action() {
        let message = ax_error_message(&AxCallError::Unsupported, "Window switch");
        assert!(message.contains("macOS"));
        let message = ax_error_message(&AxCallError::Failed(String::new()), "Menu command");
        assert_eq!(message, "Menu command failed");
    }
}
