#![cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

use super::super::*;
use super::*;

pub(crate) struct TestTemp {
    path: std::path::PathBuf,
}

impl TestTemp {
    pub(crate) fn new(prefix: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{seq}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl Drop for TestTemp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn poll_search(
    future: crate::runtime_bridge::SearchFuture,
) -> crate::runtime_bridge::SearchSnapshot {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("search test runtime");
    runtime.block_on(future)
}
pub(crate) fn assert_footer(
    state: &State,
    kind: &str,
    action: &str,
    label: &str,
    can_reveal: bool,
    can_preview: bool,
    can_copy_path: bool,
) {
    assert_eq!(state.selected_kind, kind);
    assert_eq!(state.internal.selected_primary_action, action);
    assert_eq!(state.selected_primary_label, label);
    assert_eq!(state.internal.selected_can_reveal, can_reveal);
    assert_eq!(state.selected_can_preview, can_preview);
    assert_eq!(state.internal.selected_can_copy_path, can_copy_path);
}
pub(crate) fn footer_snapshot(
    items: Vec<crate::runtime_bridge::SnapshotItem>,
) -> crate::runtime_bridge::SearchSnapshot {
    crate::runtime_bridge::SearchSnapshot {
        stale: false,
        generation: 0,
        query: String::new(),
        trigger_kind: "none".to_string(),
        trigger_label: String::new(),
        trigger_keyword: String::new(),
        trigger_placeholder: ROOT_PLACEHOLDER.to_string(),
        trigger_icon_key: String::new(),
        trigger_tone: String::new(),
        items,
        status_hint: "results".to_string(),
        select_path: None,
        buffer_count: 0,
    }
}
pub(crate) fn secondary_snapshot(
    id: &str,
    label: &str,
    shortcut: &str,
    icon_key: &str,
) -> crate::runtime_bridge::SecondaryActionSnapshot {
    let tooltip = if shortcut.is_empty() {
        format!("{label} · ⌥1")
    } else {
        format!("{label} · ⌥1 · {shortcut}")
    };
    crate::runtime_bridge::SecondaryActionSnapshot {
        id: id.to_string(),
        label: label.to_string(),
        shortcut_hint: shortcut.to_string(),
        icon_key: icon_key.to_string(),
        icon_path: String::new(),
        tooltip,
    }
}
pub(crate) fn footer_item(
    id: &str,
    kind: &str,
    action: &str,
    path: &str,
    can_reveal: bool,
    can_copy_path: bool,
    autocomplete: &str,
) -> crate::runtime_bridge::SnapshotItem {
    crate::runtime_bridge::SnapshotItem {
        id: id.to_string(),
        title: id.to_string(),
        subtitle: String::new(),
        kind: kind.to_string(),
        icon_key: kind.to_string(),
        icon_path: String::new(),
        badge: String::new(),
        path: path.to_string(),
        preview_text: String::new(),
        autocomplete: autocomplete.to_string(),
        primary_action: action.to_string(),
        can_reveal,
        can_copy_path,
        secondary_actions: Vec::new(),
        control_kind: String::new(),
        control_checked: false,
        control_value: String::new(),
        control_options: Vec::new(),
    }
}
pub(crate) fn snippet_fill_feedback(body: &str) -> crate::runtime_bridge::ActionFeedback {
    let fields = spark_core::parse_snippet_placeholders(body)
        .into_iter()
        .map(|field| crate::runtime_bridge::SnippetFillField {
            index: field.index,
            label: field.label,
            value: field.default_value,
        })
        .collect();
    crate::runtime_bridge::ActionFeedback {
        toast: String::new(),
        refresh: false,
        search: crate::runtime_bridge::SearchSnapshot::stale(),
        snippet_fill_id: "greeting".to_string(),
        snippet_fill_name: "Greeting".to_string(),
        snippet_fill_body: body.to_string(),
        snippet_fill_clipboard: String::new(),
        snippet_fill_fields: fields,
    }
}
pub(crate) fn numbered_state(count: usize) -> State {
    let items = (0..count)
        .map(|index| {
            footer_item(
                &format!("item-{index}"),
                "plugin",
                "execute_plugin",
                "",
                false,
                false,
                "",
            )
        })
        .collect();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(items));
    state
}
pub(crate) struct ClearDirContextGuard;

impl Drop for ClearDirContextGuard {
    fn drop(&mut self) {
        crate::runtime_bridge::clear_directory_context();
    }
}
