use std::borrow::Cow;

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

#[derive(Debug, Clone, PartialEq, Eq)]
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

impl ItemDraft {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        kind: ItemKind,
        primary: ItemAction,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            kind,
            icon_key: String::new(),
            path: None,
            preview_text: None,
            badge: None,
            score: 0,
            primary,
            secondary: Vec::new(),
        }
    }

    pub fn with_icon_key(mut self, icon_key: impl Into<String>) -> Self {
        self.icon_key = icon_key.into();
        self
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn with_preview_text(mut self, preview_text: impl Into<String>) -> Self {
        self.preview_text = Some(preview_text.into());
        self
    }

    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    pub fn with_score(mut self, score: i64) -> Self {
        self.score = score;
        self
    }

    pub fn with_secondary(mut self, secondary: Vec<NamedAction>) -> Self {
        self.secondary = secondary;
        self
    }

    pub fn build(self) -> SearchItem {
        draft_item(self)
    }

    pub fn build_with_control(self, control: Option<ItemControl>) -> SearchItem {
        draft_item_with_control(self, control)
    }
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

/// Returns the longest valid UTF-8 prefix of `text` whose byte length is at most `max_bytes`.
///
/// Never panics or slices mid-codepoint on multi-byte CJK or emoji sequences.
#[inline]
pub fn slice_utf8_prefix(text: &str, max_bytes: usize) -> &str {
    if max_bytes >= text.len() {
        return text;
    }
    let boundary = text.floor_char_boundary(max_bytes);
    &text[..boundary]
}

/// Truncates `text` to at most `max_chars` Unicode scalar values, borrowing without allocation
/// whenever `text` already fits.
///
/// When truncation is required and `max_chars >= 1`, the final character is `'…'`.
/// When `max_chars == 0`, returns an empty borrowed slice.
pub fn truncate_chars_cow(text: &str, max_chars: usize) -> Cow<'_, str> {
    if max_chars == 0 {
        return Cow::Borrowed("");
    }
    // Every UTF-8 codepoint is >= 1 byte, so `byte_len <= max_chars` implies `char_count <= max_chars`.
    if text.len() <= max_chars {
        return Cow::Borrowed(text);
    }
    let keep = max_chars - 1;
    let mut indices = text.char_indices();
    let Some((cut_byte, _)) = indices.nth(keep) else {
        return Cow::Borrowed(text);
    };
    if indices.next().is_none() {
        return Cow::Borrowed(text);
    }
    let mut shortened = String::with_capacity(cut_byte + '…'.len_utf8());
    shortened.push_str(&text[..cut_byte]);
    shortened.push('…');
    Cow::Owned(shortened)
}

/// Truncates `text` to at most `max_chars` Unicode scalar values, appending `'…'` when shortened.
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    truncate_chars_cow(text, max_chars).into_owned()
}

/// Truncates `text` so the returned UTF-8 string is at most `max_bytes` bytes long, borrowing
/// without allocation whenever `text.len() <= max_bytes`.
///
/// When truncation occurs and `max_bytes >= 3` (`'…'.len_utf8()`), appends `'…'`; for
/// `max_bytes < 3`, returns the longest valid UTF-8 prefix fitting in `max_bytes`.
pub fn truncate_bytes(text: &str, max_bytes: usize) -> Cow<'_, str> {
    if text.len() <= max_bytes {
        return Cow::Borrowed(text);
    }
    const ELLIPSIS: char = '…';
    const ELLIPSIS_LEN: usize = ELLIPSIS.len_utf8();
    if max_bytes < ELLIPSIS_LEN {
        return Cow::Borrowed(slice_utf8_prefix(text, max_bytes));
    }
    let prefix = slice_utf8_prefix(text, max_bytes - ELLIPSIS_LEN);
    let mut shortened = String::with_capacity(prefix.len() + ELLIPSIS_LEN);
    shortened.push_str(prefix);
    shortened.push(ELLIPSIS);
    Cow::Owned(shortened)
}
