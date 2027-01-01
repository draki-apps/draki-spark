#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::types::*;

pub(crate) fn strip_keyword(query: &str, keyword: &str) -> String {
    let trimmed = query.trim();
    if keyword.is_empty() {
        return String::new();
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if head.eq_ignore_ascii_case(keyword) {
        rest.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

pub(crate) fn parent_browse_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if !spark_core::files::is_path_browse_query(trimmed) {
        return None;
    }
    let normalized = if spark_core::files::is_windows_drive_path(trimmed) {
        trimmed.replace('\\', "/")
    } else {
        trimmed.to_string()
    };
    let without_trailing = normalized.trim_end_matches('/');
    if without_trailing.is_empty()
        || without_trailing == "~"
        || (without_trailing.len() == 2
            && without_trailing.as_bytes()[0].is_ascii_alphabetic()
            && without_trailing.as_bytes()[1] == b':')
    {
        return None;
    }
    let slash = without_trailing.rfind('/')?;
    if slash == 0 {
        return Some("/".to_string());
    }
    Some(format!("{}/", &without_trailing[..slash]))
}

pub(crate) fn is_png_path(path: &str) -> bool {
    std::path::Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

pub(crate) fn clipboard_image_on_disk(kind: &str, path: &str) -> bool {
    kind == "clipboard" && is_png_path(path) && std::path::Path::new(path.trim()).is_file()
}

pub(crate) fn format_preview_duration(duration_ms: u64) -> String {
    if duration_ms == 0 {
        return String::new();
    }
    let total_seconds = duration_ms / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Argument after a committed `keyword ` alias. `None` until the separator is typed.
pub(crate) fn collapsed_argument(raw: &str, kind: &str, keyword: &str) -> Option<String> {
    if kind == "none" || keyword.is_empty() || keyword == "/" || keyword == "~" || keyword == "'" {
        return None;
    }
    let (head, rest) = raw.trim_start().split_once(char::is_whitespace)?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    Some(rest.trim_start().to_string())
}

pub(crate) fn join_keyword(keyword: &str, visible: &str) -> String {
    if visible.is_empty() {
        format!("{keyword} ")
    } else {
        format!("{keyword} {visible}")
    }
}

pub(crate) fn is_path_trigger(kind: &str, keyword: &str) -> bool {
    (kind == "files" && (keyword.is_empty() || keyword == "/" || keyword == "~"))
        || (kind == "marks" && keyword == "'")
}

pub(crate) fn query_chrome(
    raw: &str,
    kind: &str,
    label: &str,
    keyword: &str,
    placeholder: &str,
    expanded: bool,
) -> QueryChrome {
    if expanded {
        return QueryChrome {
            input: raw.to_string(),
            kind: "none".to_string(),
            label: String::new(),
            keyword: String::new(),
            placeholder: ROOT_PLACEHOLDER.to_string(),
        };
    }
    if let Some(argument) = collapsed_argument(raw, kind, keyword) {
        return QueryChrome {
            input: argument,
            kind: kind.to_string(),
            label: label.to_string(),
            keyword: keyword.to_string(),
            placeholder: placeholder.to_string(),
        };
    }
    if is_path_trigger(kind, keyword) {
        return QueryChrome {
            input: raw.to_string(),
            kind: kind.to_string(),
            label: label.to_string(),
            keyword: keyword.to_string(),
            placeholder: placeholder.to_string(),
        };
    }
    QueryChrome {
        input: raw.to_string(),
        kind: "none".to_string(),
        label: String::new(),
        keyword: String::new(),
        placeholder: ROOT_PLACEHOLDER.to_string(),
    }
}
