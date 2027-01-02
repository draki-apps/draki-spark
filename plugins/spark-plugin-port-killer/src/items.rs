use spark_plugin_guest::{
    ActionKind, ResultItem, action_copy, action_exec, action_open_url, item_action,
};

use crate::model::PortRow;

pub(crate) fn items_from_ports(rows: &[PortRow], query: &str, limit: usize) -> Vec<ResultItem> {
    let filter = normalize_filter(query);
    let filter_lower = filter.to_ascii_lowercase();
    let filter_is_digits = !filter.is_empty() && filter.bytes().all(|b| b.is_ascii_digit());
    let exact = if filter_is_digits {
        filter.parse::<u16>().ok()
    } else {
        None
    };
    let mut matched: Vec<&PortRow> = rows
        .iter()
        .filter(|row| row_matches(row, &filter_lower, filter_is_digits))
        .collect();
    matched.sort_by(|left, right| cmp_rows(left, right, exact));
    let limit = effective_limit(limit);
    let shown = matched.len().min(limit);
    matched
        .into_iter()
        .take(limit)
        .enumerate()
        .map(|(index, row)| port_item(row, i64::try_from(shown - index).unwrap_or(0)))
        .collect()
}

pub(crate) fn effective_limit(limit: usize) -> usize {
    if limit == 0 { 50 } else { limit }
}

fn normalize_filter(query: &str) -> String {
    let text = crate::model::normalize_ws(query);
    if text.is_empty() {
        return String::new();
    }
    let lower = text.to_ascii_lowercase();
    if let Some(rest) = crate::model::keyword_tail(&lower) {
        return rest.to_owned();
    }
    text
}

fn row_matches(row: &PortRow, filter_lower: &str, is_digits: bool) -> bool {
    if filter_lower.is_empty() {
        return true;
    }
    if contains_ascii_ignore_case(&row.process, filter_lower)
        || contains_ascii_ignore_case(&row.user, filter_lower)
        || contains_ascii_ignore_case(&row.bind, filter_lower)
        || contains_ascii_ignore_case(&row.proto, filter_lower)
    {
        return true;
    }
    if is_digits {
        return row.port.to_string().contains(filter_lower) || row.pid.to_string() == filter_lower;
    }
    false
}

fn contains_ascii_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    let needle = needle_lower.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn cmp_rows(left: &PortRow, right: &PortRow, exact: Option<u16>) -> std::cmp::Ordering {
    let left_exact = exact.is_some_and(|port| left.port == port);
    let right_exact = exact.is_some_and(|port| right.port == port);
    right_exact
        .cmp(&left_exact)
        .then(left.port.cmp(&right.port))
        .then(left.proto.cmp(&right.proto))
        .then(left.pid.cmp(&right.pid))
        .then(left.bind.cmp(&right.bind))
}

fn port_item(row: &PortRow, score: i64) -> ResultItem {
    let port = row.port.to_string();
    let pid = row.pid.to_string();
    let url = format!("http://127.0.0.1:{port}");
    let mut term = action_exec("term", "Terminate (SIGTERM)", &pid);
    term.shortcut_hint.clear();
    let mut kill = action_exec("kill", "Force Kill (SIGKILL)", &pid);
    kill.shortcut_hint = "⌘⌫".to_owned();
    let mut open = action_open_url("open-url", &url);
    open.label = format!("Open {url}");
    open.shortcut_hint = "⌘O".to_owned();
    let mut copy_port = action_copy("copy-port", &port);
    copy_port.label = "Copy Port".to_owned();
    copy_port.shortcut_hint = "⌘C".to_owned();
    let mut copy_pid = action_copy("copy-pid", &pid);
    copy_pid.label = "Copy PID".to_owned();
    copy_pid.shortcut_hint = "⇧⌘C".to_owned();
    ResultItem {
        id: item_id(row),
        title: format!(":{port} · {}", row.process),
        subtitle: format!(
            "PID {pid} · {} · {} · {}",
            row.bind,
            row.proto,
            display_user(&row.user)
        ),
        icon_key: "network".to_owned(),
        badge: Some(format!(":{port}")),
        path: None,
        preview_text: Some(preview_text(row, &url)),
        autocomplete: None,
        score,
        primary_action: term,
        secondary_actions: vec![kill, open, copy_port, copy_pid],
        control: None,
    }
}

fn preview_text(row: &PortRow, url: &str) -> String {
    format!(
        "| Field | Value |\n\
         | --- | --- |\n\
         | Port | {port} |\n\
         | Bind Address | {bind} |\n\
         | Protocol | {proto} |\n\
         | Process | {process} |\n\
         | PID | {pid} |\n\
         | User | {user} |\n\
         | URL | {url} |\n",
        port = row.port,
        bind = escape_cell(&row.bind),
        proto = escape_cell(&row.proto),
        process = escape_cell(&row.process),
        pid = row.pid,
        user = escape_cell(display_user(&row.user)),
        url = escape_cell(url),
    )
}

fn item_id(row: &PortRow) -> String {
    format!(
        "port-killer:{}:{}:{}:{}",
        row.proto.to_ascii_lowercase(),
        row.port,
        row.pid,
        sanitize_id(&row.bind),
    )
}

fn sanitize_id(text: &str) -> String {
    text.chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect()
}

fn display_user(user: &str) -> &str {
    let trimmed = user.trim();
    if trimmed.is_empty() { "-" } else { trimmed }
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

pub(crate) fn guide_item(title: &str, detail: &str) -> ResultItem {
    ResultItem {
        id: "port-killer:error".to_owned(),
        title: title.to_owned(),
        subtitle: crate::model::truncate_chars(detail.trim(), 160),
        icon_key: "network".to_owned(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("copy-error", "Copy", "↩", ActionKind::CopyText, title),
        secondary_actions: Vec::new(),
        control: None,
    }
}
