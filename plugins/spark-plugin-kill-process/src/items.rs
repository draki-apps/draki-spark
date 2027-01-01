use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

use crate::rows::{ProcessRow, process_basename, process_subtitle};

pub fn items_from_processes(rows: &[ProcessRow], query: &str, limit: usize) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(query);
    let mut items = Vec::new();
    for row in rows {
        let title = process_basename(&row.command);
        let pid = row.pid.to_string();
        let Some(score) = scorer.score(&[title.as_str(), row.command.as_str(), pid.as_str()])
        else {
            continue;
        };
        items.push(ResultItem {
            id: pid.clone(),
            title,
            subtitle: process_subtitle(row),
            icon_key: "process".to_owned(),
            badge: Some("SIGTERM".to_owned()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: item_action(
                "term",
                "Terminate (SIGTERM)",
                "↩",
                ActionKind::PluginExecute,
                pid.clone(),
            ),
            secondary_actions: vec![item_action(
                "kill",
                "Force Kill (SIGKILL)",
                "⌘⌫",
                ActionKind::PluginExecute,
                pid,
            )],
            control: None,
        });
        if items.len() >= limit {
            break;
        }
    }
    items
}

pub fn guide_item(title: &str, detail: &str) -> ResultItem {
    ResultItem {
        id: "error".to_owned(),
        title: title.to_owned(),
        subtitle: truncate_chars(detail.trim(), 160),
        icon_key: "process".to_owned(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("copy", "Copy", "↩", ActionKind::CopyText, title),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut shortened: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    shortened.push('…');
    shortened
}
