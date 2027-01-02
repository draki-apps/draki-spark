use std::path::{Path, PathBuf};

use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, action_reveal, item_action};

use super::parse::is_windows_drive_path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VimMatch {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
    pub text: String,
}

pub fn parse_vimgrep(line: &str) -> Option<VimMatch> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while start < bytes.len() {
        if bytes[start] != b':' {
            start += 1;
            continue;
        }
        let after = &line[start + 1..];
        let Some((line_no, rest)) = take_u32(after) else {
            start += 1;
            continue;
        };
        if !rest.starts_with(':') {
            start += 1;
            continue;
        }
        let Some((column, rest)) = take_u32(&rest[1..]) else {
            start += 1;
            continue;
        };
        if !rest.starts_with(':') || line_no == 0 {
            start += 1;
            continue;
        }
        let path = &line[..start];
        if path.is_empty() {
            start += 1;
            continue;
        }
        return Some(VimMatch {
            path: PathBuf::from(path),
            line: line_no,
            column,
            text: rest[1..].to_owned(),
        });
    }
    None
}

fn take_u32(text: &str) -> Option<(u32, &str)> {
    let digits: String = text.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 9 {
        return None;
    }
    let value = digits.parse::<u32>().ok()?;
    Some((value, &text[digits.len()..]))
}

pub fn match_item(parsed: &VimMatch, root: &Path, index: usize) -> ResultItem {
    let raw_parsed = parsed.path.to_string_lossy();
    let absolute = if parsed.path.is_absolute() || is_windows_drive_path(&raw_parsed) {
        parsed.path.clone()
    } else {
        root.join(&parsed.path)
    };
    let abs = absolute.display().to_string();
    let col = parsed.column.max(1);
    let file_name = abs
        .rsplit(['/', '\\'])
        .find(|segment| !segment.is_empty())
        .unwrap_or(&abs)
        .to_owned();
    let relative = display_relative(root, &absolute);
    let body = truncate_chars(parsed.text.trim(), 180);
    let preview = truncate_chars(&format!("{relative}:{}:{col}\n{body}", parsed.line), 240);
    let location = format!("{abs}:{}:{col}", parsed.line);
    ResultItem {
        id: format!("live-grep:{abs}:{}:{}", parsed.line, parsed.column),
        title: format!("{file_name}:{}:{col}", parsed.line),
        subtitle: format!("{relative}:{}:{col} · {body}", parsed.line),
        icon_key: "search".to_owned(),
        badge: Some(format!(":{}:{col}", parsed.line)),
        path: Some(abs.clone()),
        preview_text: Some(preview),
        autocomplete: None,
        score: 10_000 - index as i64,
        primary_action: item_action("open", "Open", "↩", ActionKind::OpenPath, abs.clone()),
        secondary_actions: vec![
            open_at_line_action(&location),
            item_action(
                "copy-path",
                "Copy Path",
                "⌘C",
                ActionKind::CopyPath,
                abs.clone(),
            ),
            item_action(
                "copy-line",
                "Copy file:line:col",
                "⇧⌘C",
                ActionKind::CopyText,
                location,
            ),
            action_reveal("reveal", abs),
        ],
        control: None,
    }
}

fn open_at_line_action(location: &str) -> ItemAction {
    ItemAction {
        id: "open-at-line".to_owned(),
        label: "Open at Line in Editor".to_owned(),
        shortcut_hint: "⌘↵".to_owned(),
        icon_key: Some("code".to_owned()),
        kind: ActionKind::PluginExecute,
        target: location.to_owned(),
        app_name: None,
    }
}

fn display_relative(root: &Path, path: &Path) -> String {
    if let Ok(relative) = path.strip_prefix(root)
        && !relative.as_os_str().is_empty()
    {
        return relative.display().to_string();
    }
    let root_norm = root.to_string_lossy().replace('\\', "/");
    let root_trimmed = root_norm.trim_end_matches('/');
    let path_norm = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = path_norm
        .strip_prefix(root_trimmed)
        .and_then(|rest| rest.strip_prefix('/'))
        && !rest.is_empty()
    {
        return rest.to_owned();
    }
    path.display().to_string()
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

pub fn hint_item(id: &str, title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        icon_key: "search".to_owned(),
        badge: Some("rg".to_owned()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("copy", "Copy", "↩", ActionKind::CopyText, title.to_owned()),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub fn usage_hint() -> ResultItem {
    ResultItem {
        id: "live-grep:hint:usage".to_owned(),
        title: "Search file contents".to_owned(),
        subtitle: "Try -t rust -i TODO, or -g '*.rs' -F needle".to_owned(),
        icon_key: "search".to_owned(),
        badge: Some("rg ".to_owned()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action(
            "complete",
            "Complete",
            "Tab",
            ActionKind::CompleteQuery,
            "rg ",
        ),
        secondary_actions: Vec::new(),
        control: None,
    }
}
