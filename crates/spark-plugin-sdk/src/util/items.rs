use spark_core::{ItemAction, ItemControl, ItemKind, NamedAction, SearchItem};

pub fn named(id: &str, label: &str, shortcut: &str, action: ItemAction) -> NamedAction {
    NamedAction::new(id, label, shortcut, action)
}

pub fn named_with_icon(
    id: &str,
    label: &str,
    shortcut: &str,
    icon_key: &str,
    action: ItemAction,
) -> NamedAction {
    named(id, label, shortcut, action).with_icon(icon_key)
}

pub struct ItemDraft {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: ItemKind,
    pub icon_key: String,
    pub path: Option<String>,
    pub preview_text: Option<String>,
    pub badge: Option<String>,
    pub score: i64,
    pub primary: ItemAction,
    pub secondary: Vec<NamedAction>,
}

pub fn draft_item(draft: ItemDraft) -> SearchItem {
    draft_item_with_control(draft, None)
}

pub fn draft_item_with_control(draft: ItemDraft, control: Option<ItemControl>) -> SearchItem {
    SearchItem {
        id: draft.id,
        title: draft.title,
        subtitle: draft.subtitle,
        kind: draft.kind,
        icon_key: draft.icon_key,
        path: draft.path,
        preview_text: draft.preview_text,
        badge: draft.badge,
        autocomplete: None,
        score: draft.score,
        primary_action: draft.primary,
        secondary_actions: draft.secondary,
        control,
    }
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut shortened: String = text.chars().take(keep).collect();
    shortened.push('…');
    shortened
}
