use spark_core::{
    ControlChoice, ItemAction as CoreAction, ItemControl as CoreControl, ItemKind, NamedAction,
    PluginActionOutcome, SearchItem,
};
use spark_preview::{FilePreview, PreviewDirEntry};

use super::draki::spark_plugin::types::{self, ActionKind};

pub(super) fn map_result(plugin_id: &str, item: types::ResultItem) -> SearchItem {
    let prefix = format!("{plugin_id}:");
    let id = if item.id.starts_with(&prefix) {
        item.id
    } else {
        format!("{prefix}{}", item.id)
    };
    SearchItem {
        id,
        title: item.title,
        subtitle: item.subtitle,
        kind: ItemKind::Plugin,
        icon_key: item.icon_key,
        path: item.path,
        preview_text: item.preview_text,
        badge: item.badge,
        autocomplete: item.autocomplete,
        score: item.score,
        primary_action: map_action(plugin_id, &item.primary_action),
        secondary_actions: item
            .secondary_actions
            .iter()
            .map(|action| NamedAction {
                id: action.id.clone(),
                label: action.label.clone(),
                shortcut_hint: action.shortcut_hint.clone(),
                icon_key: action_icon(action),
                action: map_action(plugin_id, action),
            })
            .collect(),
        control: item
            .control
            .as_ref()
            .map(|control| map_control(plugin_id, control)),
    }
}

pub(super) fn map_action(plugin_id: &str, action: &types::ItemAction) -> CoreAction {
    let target = action.target.clone();
    match action.kind {
        ActionKind::OpenUrl => CoreAction::OpenUrl { url: target },
        ActionKind::CopyText => CoreAction::CopyText { text: target },
        ActionKind::CopyPath => CoreAction::CopyPath { path: target },
        ActionKind::PasteText => CoreAction::PasteText { text: target },
        ActionKind::RevealInFinder => CoreAction::RevealInFinder { path: target },
        ActionKind::OpenPath => CoreAction::OpenPath { path: target },
        ActionKind::OpenWithApp => CoreAction::OpenWithApp {
            path: target,
            app: action.app_name.clone().unwrap_or_default(),
        },
        ActionKind::CompleteQuery => CoreAction::CompleteQuery { query: target },
        ActionKind::PluginExecute => CoreAction::ExecutePlugin {
            plugin_id: plugin_id.to_string(),
            action_id: action.id.clone(),
            payload: target,
        },
    }
}

pub(super) fn map_outcome(outcome: types::ActionOutcome) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url,
        replace_query: outcome.replace_query,
        refresh_results: outcome.refresh_results,
    }
}

pub(super) fn action_icon_key(kind: ActionKind) -> Option<String> {
    match kind {
        ActionKind::RevealInFinder => Some("finder".to_owned()),
        ActionKind::CopyText | ActionKind::CopyPath => Some("copy".to_owned()),
        ActionKind::PasteText => Some("paste".to_owned()),
        ActionKind::OpenPath => Some("folder".to_owned()),
        ActionKind::OpenWithApp => Some("app".to_owned()),
        ActionKind::OpenUrl | ActionKind::CompleteQuery | ActionKind::PluginExecute => None,
    }
}

fn action_icon(action: &types::ItemAction) -> Option<String> {
    action
        .icon_key
        .clone()
        .filter(|key| !key.is_empty())
        .or_else(|| action_icon_key(action.kind))
}

fn map_control(plugin_id: &str, control: &types::ItemControl) -> CoreControl {
    match control {
        types::ItemControl::Toggle(toggle) => CoreControl::Toggle {
            checked: toggle.checked,
            action: map_action(plugin_id, &toggle.action),
        },
        types::ItemControl::Choices(choices) => CoreControl::Choices {
            selected: choices.selected.clone(),
            options: choices
                .options
                .iter()
                .map(|option| ControlChoice {
                    value: option.value.clone(),
                    label: option.label.clone(),
                    action: map_action(plugin_id, &option.action),
                })
                .collect(),
        },
    }
}

pub(super) fn sort_scored(items: &mut [(i32, SearchItem)]) {
    items.sort_by(|left, right| {
        right
            .1
            .score
            .cmp(&left.1.score)
            .then_with(|| right.0.cmp(&left.0))
            .then_with(|| left.1.id.cmp(&right.1.id))
    });
}

pub(super) fn preview_to_wit(preview: FilePreview) -> types::PreviewDocument {
    types::PreviewDocument {
        path: preview.path,
        name: preview.name,
        kind: preview.kind,
        language: preview.language,
        summary: preview.summary,
        markdown: preview.markdown,
        entries: preview
            .entries
            .into_iter()
            .map(|entry| types::PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated: preview.truncated,
        image_path: preview.image_path,
        width: preview.width,
        height: preview.height,
        page: preview.page,
        page_count: preview.page_count,
        duration_ms: preview.duration_ms,
    }
}

pub(super) fn preview_from_wit(doc: types::PreviewDocument) -> FilePreview {
    FilePreview {
        path: doc.path,
        name: doc.name,
        kind: doc.kind,
        language: doc.language,
        summary: doc.summary,
        markdown: doc.markdown,
        entries: doc
            .entries
            .into_iter()
            .map(|entry| PreviewDirEntry {
                name: entry.name,
                path: entry.path,
                is_dir: entry.is_dir,
                meta: entry.meta,
            })
            .collect(),
        truncated: doc.truncated,
        image_path: doc.image_path,
        width: doc.width,
        height: doc.height,
        page: doc.page,
        page_count: doc.page_count,
        duration_ms: doc.duration_ms,
    }
}
