//! Result rows: system summary plus kill, stop, and copy actions.

use std::path::Path;

use spark_plugin_guest::{ActionKind, HostApi, ItemAction, ResultItem, item_action};

use super::model::{
    HostOs, HostStats, PROCESS_SCORE_BASE, ProcessRow, SUMMARY_SCORE, SortMode, SummaryInput,
    TopQuery,
};
use super::names::{
    decode_state, format_memory_bytes, format_system_subtitle, format_system_title, is_stopped,
    process_display_name, process_item_path, sort_badge, sort_switch_label, sort_switch_query,
    truncate_chars,
};
use super::signal::pid_is_protected;

pub(crate) fn items_from_processes(
    rows: &[ProcessRow],
    query: &TopQuery,
    stats: &HostStats,
    os: HostOs,
    host: &impl HostApi,
    limit: usize,
) -> Vec<ResultItem> {
    let selected = super::rank::select_rows(rows, query);
    let mut items = Vec::with_capacity(selected.len() + 1);
    if query.filter.trim().is_empty() {
        items.push(system_summary_item(rows, query.sort, stats));
    }
    for (index, row) in selected.iter().enumerate() {
        items.push(process_item(
            row,
            query.sort,
            PROCESS_SCORE_BASE - i64::try_from(index).unwrap_or(i64::MAX),
            os,
            host,
        ));
    }
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
}

pub(crate) fn system_summary_item(
    rows: &[ProcessRow],
    sort: SortMode,
    stats: &HostStats,
) -> ResultItem {
    let input = SummaryInput {
        cpu_percent: stats.cpu_percent.unwrap_or_else(|| total_cpu(rows)),
        load: stats.load,
        memory_bytes: summary_memory(rows, stats),
        sort,
    };
    let query = sort_switch_query(sort);
    ResultItem {
        id: "summary".to_owned(),
        title: format_system_title(rows.len()),
        subtitle: format_system_subtitle(&input),
        icon_key: "process".to_owned(),
        badge: Some(sort_badge(sort).to_owned()),
        path: None,
        preview_text: Some(format_system_preview(&input, rows.len())),
        autocomplete: None,
        score: SUMMARY_SCORE,
        primary_action: item_action(
            "switch-sort",
            sort_switch_label(sort),
            "↩",
            ActionKind::CompleteQuery,
            query,
        ),
        secondary_actions: vec![item_action(
            "switch-sort",
            sort_switch_label(sort),
            "↩",
            ActionKind::CompleteQuery,
            query,
        )],
        control: None,
    }
}

fn process_item(
    row: &ProcessRow,
    sort: SortMode,
    score: i64,
    os: HostOs,
    host: &impl HostApi,
) -> ResultItem {
    let title = process_display_name(&row.command);
    let path = process_item_path(&row.command);
    let pid = row.pid.to_string();
    let (primary, secondary) = process_actions(row, path.as_deref(), os, host);
    ResultItem {
        id: pid,
        title,
        subtitle: process_subtitle(row),
        icon_key: "process".to_owned(),
        badge: Some(process_badge(row, sort)),
        path,
        preview_text: Some(process_preview(row)),
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: secondary,
        control: None,
    }
}

fn process_subtitle(row: &ProcessRow) -> String {
    format!(
        "PID {} · {} MB ({:.1}%) · {:.1}% CPU · {} · {}",
        row.pid,
        row.rss_kb / 1024,
        row.pmem,
        row.cpu,
        row.user,
        row.etime,
    )
}

fn process_badge(row: &ProcessRow, sort: SortMode) -> String {
    match sort {
        SortMode::Memory => format_memory_bytes(row.rss_kb.saturating_mul(1024)),
        SortMode::Pid => format!("PID {}", row.pid),
        SortMode::Cpu => format!("{:.1}% CPU", row.cpu),
    }
}

fn process_preview(row: &ProcessRow) -> String {
    let title = process_display_name(&row.command);
    format!(
        "**{title}**\n\n\
         - **PID:** {pid}\n\
         - **PPID:** {ppid}\n\
         - **User:** {user}\n\
         - **State:** {state}\n\
         - **CPU:** {cpu:.1}%\n\
         - **Memory:** {memory} ({pmem:.1}%)\n\
         - **Uptime:** {etime}\n\n\
         **Command**\n\
         ```\n\
         {command}\n\
         ```",
        pid = row.pid,
        ppid = row.ppid,
        user = row.user,
        state = decode_state(&row.state),
        cpu = row.cpu,
        memory = format_memory_bytes(row.rss_kb.saturating_mul(1024)),
        pmem = row.pmem,
        etime = row.etime,
        command = row.command,
    )
}

fn process_actions(
    row: &ProcessRow,
    path: Option<&str>,
    os: HostOs,
    host: &impl HostApi,
) -> (ItemAction, Vec<ItemAction>) {
    let pid = row.pid.to_string();
    let protected = pid_is_protected(row.pid);
    let unix = !matches!(os, HostOs::Windows);
    let stopped = is_stopped(&row.state);
    let primary = if protected {
        item_action(
            "copy-pid",
            "Copy PID",
            "↩",
            ActionKind::CopyText,
            pid.clone(),
        )
    } else if stopped && unix {
        plugin_action("cont", "Resume (SIGCONT)", "↩", &pid)
    } else {
        plugin_action("term", "Quit (SIGTERM)", "↩", &pid)
    };
    let mut secondary = Vec::new();
    if !protected {
        secondary.push(plugin_action("kill", "Force Kill (SIGKILL)", "⌘⌫", &pid));
        if unix && stopped {
            secondary.push(plugin_action("cont", "Resume (SIGCONT)", "⌘.", &pid));
        } else if unix {
            secondary.push(plugin_action("stop", "Suspend (SIGSTOP)", "⌘.", &pid));
        }
    }
    secondary.push(item_action(
        "copy-pid",
        "Copy PID",
        "⌘C",
        ActionKind::CopyText,
        pid,
    ));
    secondary.push(item_action(
        "copy-command",
        "Copy Command",
        "⇧⌘C",
        ActionKind::CopyText,
        row.command.clone(),
    ));
    if let Some(path) = path
        && path_exists(host, path)
    {
        secondary.push(item_action(
            "reveal",
            "Reveal in Finder",
            "⌘R",
            ActionKind::RevealInFinder,
            path,
        ));
    }
    (primary, secondary)
}

fn plugin_action(id: &str, label: &str, shortcut: &str, pid: &str) -> ItemAction {
    item_action(id, label, shortcut, ActionKind::PluginExecute, pid)
}

fn path_exists(host: &impl HostApi, path: &str) -> bool {
    Path::new(path).is_absolute() && host.fs_stat(path).is_ok_and(|stat| stat.exists)
}

fn total_cpu(rows: &[ProcessRow]) -> f64 {
    rows.iter().map(|row| row.cpu).sum()
}

fn summary_memory(rows: &[ProcessRow], stats: &HostStats) -> Option<u64> {
    if stats.memory_bytes.is_some() {
        return stats.memory_bytes;
    }
    rows.iter().map(|row| row.rss_kb.saturating_mul(1024)).max()
}

fn format_system_preview(input: &SummaryInput, process_count: usize) -> String {
    format!(
        "**{}**\n\n{}",
        format_system_title(process_count),
        format_system_subtitle(input)
    )
}

pub(crate) fn guide_item(title: &str, detail: &str) -> ResultItem {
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
        primary_action: item_action("copy-error", "Copy", "↩", ActionKind::CopyText, title),
        secondary_actions: Vec::new(),
        control: None,
    }
}
