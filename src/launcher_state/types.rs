#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TriggerChrome<'a> {
    pub(crate) kind: &'a str,
    pub(crate) label: &'a str,
    pub(crate) keyword: &'a str,
    pub(crate) placeholder: &'a str,
    pub(crate) icon_key: &'a str,
    pub(crate) tone: &'a str,
}

pub(crate) struct QueryChrome {
    pub(crate) input: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) keyword: String,
    pub(crate) placeholder: String,
}

#[derive(Debug, Clone)]
pub(crate) struct SelectionFooter {
    pub(crate) primary_action: String,
    pub(crate) primary_label: String,
    pub(crate) can_reveal: bool,
    pub(crate) can_preview: bool,
    pub(crate) can_copy_path: bool,
}

/// One Normal-mode footer slot. Letters stay aligned with `activate_leap_action`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct LeapActionDisplay {
    pub letter: String,
    pub label: String,
    pub hint: String,
    pub test_id: String,
    pub action: String,
}

/// A jump-list location: the query plus the selected result id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct JumpEntry {
    pub query: String,
    pub selected_id: String,
}

pub(crate) const ROOT_PLACEHOLDER: &str =
    "Search apps, files, math, or gg · ddg · gpt · gh · cb · /";
pub(crate) const LEAP_LETTERS: [&str; 5] = ["A", "S", "D", "F", "G"];
pub(crate) const PREVIEW_LEAP_KEYS: [&str; 10] = ["T", "U", "O", "P", "Z", "X", "C", "V", "B", "N"];
pub(crate) const JUMP_LIMIT: usize = 32;
pub(crate) const FULL_PAGE_ROWS: usize = 8;
pub(crate) const HALF_PAGE_ROWS: usize = 4;

/// Saved launcher rows restored when leaving Vim Normal Marks (`'`) mode via `Esc`.
#[derive(Debug, Clone)]
pub(crate) struct MarksRestoreSnapshot {
    pub(crate) items: Vec<super::super::DisplayItem>,
    pub(crate) selected_index: usize,
    pub(crate) preview_open: bool,
    pub(crate) status_toast: String,
}

/// Pre-`Ctrl+R` launcher draft and selection restored on `Esc` / `Ctrl+[`.
#[derive(Debug, Clone)]
pub(crate) struct HistoryOverlayRestore {
    pub(crate) query: String,
    pub(crate) keyword_expanded: bool,
    pub(crate) items: Vec<super::super::DisplayItem>,
    pub(crate) selected_index: usize,
    pub(crate) preview_open: bool,
    pub(crate) status_toast: String,
    pub(crate) vim_normal: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct InternalState {
    /// Backspace just restored a keyword alias, so the trailing space must not re-collapse.
    pub(crate) keyword_expanded: bool,
    pub(crate) trigger_keyword: String,
    pub(crate) selected_preview: String,
    pub(crate) selected_primary_action: String,
    pub(crate) selected_can_reveal: bool,
    pub(crate) selected_can_copy_path: bool,
    pub(crate) selected_control_kind: String,
    pub(crate) selected_autocomplete: String,
    pub(crate) preview_duration_ms: u64,
    pub(crate) preview_focus_key: String,
    pub(crate) leap_actions: Vec<LeapActionDisplay>,
    pub(crate) jump_list: Vec<JumpEntry>,
    /// Index of the current jump-list entry. Forward entries live after the cursor.
    pub(crate) jump_cursor: usize,
    pub(crate) pending_jump_id: String,
    pub(crate) pending_select_path: String,
    pub(crate) jump_nav: bool,
    pub(crate) summon_jump_armed: bool,
    pub(crate) snippet_fill_body: String,
    pub(crate) snippet_fill_clipboard: String,
    pub(crate) snip_index_0: u32,
    pub(crate) snip_index_1: u32,
    pub(crate) snip_index_2: u32,
    pub(crate) snip_index_3: u32,
    pub(crate) snip_index_4: u32,
    pub(crate) snip_index_5: u32,
    pub(crate) ring_dir: String,
    pub(crate) grep_case: bool,
    pub(crate) grep_word: bool,
    pub(crate) grep_regex: bool,
    pub(crate) grep_ignored: bool,
    pub(crate) clean_query: String,
    pub(crate) engine_query: String,
    pub(crate) marks_restore: Option<MarksRestoreSnapshot>,
    pub(crate) preserve_toast_on_reload: bool,
    pub(crate) ghost_full_query: String,
    pub(crate) history_nav: spark_core::HistoryNavigator,
    pub(crate) history_draft_expanded: bool,
    pub(crate) history_restore: Option<HistoryOverlayRestore>,
}
