//! Display names, bundle paths, and memory formatting for process rows.

use std::path::Path;

use super::model::{SortMode, SummaryInput};

pub(crate) fn executable_token(command: &str) -> &str {
    macos_bundle_executable(command)
        .unwrap_or_else(|| command.split_whitespace().next().unwrap_or(command))
}

fn macos_bundle_executable(command: &str) -> Option<&str> {
    let lower = command.to_ascii_lowercase();
    let marker = ".app/contents/macos/";
    let idx = lower.find(marker)?;
    let mut cursor = idx + marker.len();
    let tail = command[cursor..].trim_start();
    cursor = command.len() - command[cursor..].trim_start().len();
    if tail.is_empty() {
        return None;
    }
    let mut included = 0usize;
    for token in tail.split_whitespace() {
        if included > 0 && token.starts_with('-') {
            break;
        }
        let rest = &command[cursor..];
        let rel = rest.find(token)?;
        cursor += rel + token.len();
        included += 1;
    }
    (included > 0).then_some(&command[..cursor])
}

pub(crate) fn process_basename(command: &str) -> String {
    let exe = executable_token(command);
    Path::new(exe)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| exe.to_owned())
}

pub(crate) fn app_bundle_path(command: &str) -> Option<String> {
    let lower = command.to_ascii_lowercase();
    let end = if let Some(idx) = lower.find(".app/") {
        idx + ".app".len()
    } else if let Some(idx) = lower.find(".app ") {
        idx + ".app".len()
    } else if lower.trim_end().ends_with(".app") {
        lower.trim_end().len()
    } else {
        return None;
    };
    let bundle = command[..end].trim();
    if bundle.starts_with('/') {
        Some(bundle.to_owned())
    } else {
        None
    }
}

pub(crate) fn process_display_name(command: &str) -> String {
    if let Some(bundle) = app_bundle_path(command) {
        let name = Path::new(&bundle)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty());
        if let Some(name) = name {
            return name;
        }
    }
    process_basename(command)
}

pub(crate) fn process_item_path(command: &str) -> Option<String> {
    if let Some(bundle) = app_bundle_path(command) {
        return Some(bundle);
    }
    let exe = executable_token(command);
    if exe.starts_with('/') {
        Some(exe.to_owned())
    } else {
        None
    }
}

pub(crate) fn decode_state(state: &str) -> &'static str {
    match state.trim().chars().next() {
        Some('R') => "Running",
        Some('S') | Some('I') => "Sleeping",
        Some('T') => "Stopped",
        Some('Z') => "Zombie",
        Some('D') | Some('U') => "Uninterruptible",
        _ => "Unknown",
    }
}

pub(crate) fn is_stopped(state: &str) -> bool {
    state.trim().starts_with('T')
}

pub(crate) fn format_system_title(process_count: usize) -> String {
    if process_count == 1 {
        "System Activity · 1 Process".to_owned()
    } else {
        format!("System Activity · {process_count} Processes")
    }
}

pub(crate) fn format_system_subtitle(input: &SummaryInput) -> String {
    let mut parts = vec![format!("CPU {:.1}%", input.cpu_percent)];
    if let Some(load) = input.load {
        parts.push(format!("Load {:.2} {:.2} {:.2}", load[0], load[1], load[2]));
    }
    if let Some(bytes) = input.memory_bytes {
        parts.push(format!("Top Memory {}", format_memory_bytes(bytes)));
    }
    parts.push(sort_hint(input.sort).to_owned());
    parts.join(" · ")
}

pub(crate) fn format_memory_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= 10.0 * GB {
        format!("{:.1} GB", value / GB)
    } else if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{} MB", (value / MB).round() as u64)
    } else if value >= KB {
        format!("{} KB", (value / KB).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn sort_hint(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "Sort: CPU (type `top mem` for RAM)",
        SortMode::Memory => "Sort: Memory (type `top cpu` for CPU)",
        SortMode::Pid => "Sort: PID (type `top cpu` for CPU)",
    }
}

pub(crate) fn sort_badge(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "CPU",
        SortMode::Memory => "MEM",
        SortMode::Pid => "PID",
    }
}

pub(crate) fn sort_switch_query(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "top mem ",
        SortMode::Memory | SortMode::Pid => "top cpu ",
    }
}

pub(crate) fn sort_switch_label(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "Sort by Memory",
        SortMode::Memory | SortMode::Pid => "Sort by CPU",
    }
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut shortened: String = text.chars().take(keep).collect();
    shortened.push('…');
    shortened
}
