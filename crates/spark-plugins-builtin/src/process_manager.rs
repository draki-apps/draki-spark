//! Process manager (`top`): live CPU and memory snapshot with safe signals.

use std::path::Path;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "process-manager",
    name: "Process Manager",
    description: "Monitor CPU, memory, and manage running processes",
    trigger: "top",
    icon_key: "process",
    accent_hex: "#FF453A",
    category: "System",
    placeholder: "Filter processes, or type `cpu` / `mem`",
    debounce_ms: 80,
};

const MAX_PROCESS_ROWS: usize = 40;
const SUMMARY_SCORE: i64 = 2_000_000;
const PROCESS_SCORE_BASE: i64 = 1_000_000;

const GLOBAL_QUERIES: &[&str] = &[
    "top",
    "进程",
    "进程管理",
    "活动监视器",
    "任务管理器",
    "cpu占用",
    "内存占用",
    "activity monitor",
    "process manager",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortMode {
    Cpu,
    Memory,
    Pid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TopQuery {
    pub sort: SortMode,
    pub filter: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ProcessRow {
    pub pid: u32,
    pub ppid: u32,
    pub user: String,
    pub cpu: f64,
    pub pmem: f64,
    pub rss_kb: u64,
    pub etime: String,
    pub state: String,
    pub command: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VmStat {
    pub page_size: u64,
    pub pages_free: u64,
    pub pages_active: u64,
    pub pages_inactive: u64,
    pub pages_speculative: u64,
    pub pages_wired: u64,
    pub pages_compressor: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SummaryInput {
    pub cpu_percent: f64,
    pub load: Option<[f64; 3]>,
    pub memory_bytes: Option<u64>,
    pub sort: SortMode,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct HostStats {
    pub load: Option<[f64; 3]>,
    pub memory_bytes: Option<u64>,
}

#[derive(Clone, Default)]
pub(crate) struct ProcessManagerPlugin;

impl ProcessManagerPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn matches_global_query(query: &str) -> bool {
        let normalized = normalize_global(query);
        !normalized.is_empty()
            && GLOBAL_QUERIES
                .iter()
                .any(|candidate| *candidate == normalized)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let parsed = query_from_context(ctx);
        let ps = ps_command();
        let (ps_result, stats) =
            tokio::join!(util::run_command(&ps, cancel), collect_host_stats(cancel),);
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let output = match ps_result {
            Ok(output) if output.ok => output,
            Ok(output) => return vec![guide_item("Unable to list processes", &output.stderr)],
            Err(_) => return Vec::new(),
        };
        let rows = parse_process_listing(&output.stdout);
        items_from_processes(&rows, &parsed, &stats)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let pid = parse_pid(payload)?;
        if pid_is_protected(pid) {
            anyhow::bail!("refusing to signal pid {pid}");
        }
        let (signal, toast) = plan_signal(action_id, pid)?;
        let command = signal_command(pid, signal);
        let output = util::run_command(&command, cancel).await?;
        if !output.ok {
            return Err(util::command_error(&command.program, &output));
        }
        Ok(util::outcome(toast, false))
    }
}

impl BuiltinPlugin for ProcessManagerPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

pub fn matches_global_query(query: &str) -> bool {
    ProcessManagerPlugin::matches_global_query(query)
}

pub(crate) fn parse_top_query(text: &str) -> TopQuery {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return TopQuery {
            sort: SortMode::Cpu,
            filter: String::new(),
        };
    }
    let (head, rest) = split_head(trimmed);
    match sort_mode_keyword(head) {
        Some(sort) => TopQuery {
            sort,
            filter: rest.trim().to_owned(),
        },
        None => TopQuery {
            sort: SortMode::Cpu,
            filter: trimmed.to_owned(),
        },
    }
}

pub(crate) fn ps_command() -> ShellCommand {
    #[cfg(windows)]
    {
        ShellCommand::new("tasklist", ["/FO", "CSV", "/NH"])
    }
    #[cfg(not(windows))]
    {
        ShellCommand::new(
            "ps",
            [
                "-axo",
                "pid=,ppid=,user=,pcpu=,pmem=,rss=,etime=,state=,args=",
            ],
        )
    }
}

pub(crate) fn signal_command(pid: u32, signal: &str) -> ShellCommand {
    #[cfg(windows)]
    {
        windows_signal_command(pid, signal)
    }
    #[cfg(not(windows))]
    {
        ShellCommand::new("/bin/kill", [format!("-{signal}"), pid.to_string()])
    }
}

pub(crate) fn parse_ps_output(text: &str) -> Vec<ProcessRow> {
    text.lines().filter_map(parse_ps_line).collect()
}

fn parse_process_listing(text: &str) -> Vec<ProcessRow> {
    #[cfg(windows)]
    {
        parse_tasklist_csv(text)
    }
    #[cfg(not(windows))]
    {
        parse_ps_output(text)
    }
}

pub(crate) fn parse_ps_line(line: &str) -> Option<ProcessRow> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    let pid = parts.next()?.parse::<u32>().ok()?;
    let ppid = parts.next()?.parse::<u32>().ok()?;
    let user = parts.next()?.to_owned();
    let cpu = parts.next()?.parse::<f64>().ok()?;
    let pmem = parts.next()?.parse::<f64>().ok()?;
    let rss_kb = parts.next()?.parse::<u64>().ok()?;
    let etime = parts.next()?.to_owned();
    let state = parts.next()?.to_owned();
    let command = parts.collect::<Vec<_>>().join(" ");
    if command.is_empty() {
        return None;
    }
    Some(ProcessRow {
        pid,
        ppid,
        user,
        cpu,
        pmem,
        rss_kb,
        etime,
        state,
        command,
    })
}

pub(crate) fn parse_vm_stat(text: &str) -> Option<VmStat> {
    let mut page_size = None;
    let mut pages_free = None;
    let mut pages_active = None;
    let mut pages_inactive = None;
    let mut pages_speculative = None;
    let mut pages_wired = None;
    let mut pages_compressor = None;
    let mut saw_page = false;

    for line in text.lines() {
        if page_size.is_none() {
            page_size = parse_page_size(line);
        }
        let Some((name, value)) = parse_labeled_count(line) else {
            continue;
        };
        let slot = match name.as_str() {
            "pages free" => &mut pages_free,
            "pages active" => &mut pages_active,
            "pages inactive" => &mut pages_inactive,
            "pages speculative" => &mut pages_speculative,
            "pages wired down" => &mut pages_wired,
            "pages occupied by compressor" => &mut pages_compressor,
            _ => continue,
        };
        *slot = Some(value);
        saw_page = true;
    }

    if page_size.is_none() && !saw_page {
        return None;
    }
    Some(VmStat {
        page_size: page_size.unwrap_or(4096),
        pages_free: pages_free.unwrap_or(0),
        pages_active: pages_active.unwrap_or(0),
        pages_inactive: pages_inactive.unwrap_or(0),
        pages_speculative: pages_speculative.unwrap_or(0),
        pages_wired: pages_wired.unwrap_or(0),
        pages_compressor: pages_compressor.unwrap_or(0),
    })
}

pub(crate) fn parse_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut values = [0.0; 3];
    let mut count = 0;
    for token in text.split(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == '-')) {
        if token.is_empty() || token == "." || token == "-" {
            continue;
        }
        let Ok(value) = token.parse::<f64>() else {
            continue;
        };
        if count < 3 {
            values[count] = value;
            count += 1;
        }
    }
    (count == 3).then_some(values)
}

pub(crate) fn parse_memsize(text: &str) -> Option<u64> {
    text.split_whitespace().next()?.parse().ok()
}

pub(crate) fn used_memory_bytes(stat: &VmStat) -> u64 {
    let pages = stat
        .pages_active
        .saturating_add(stat.pages_wired)
        .saturating_add(stat.pages_compressor);
    pages.saturating_mul(stat.page_size)
}

pub(crate) fn memory_from_sources(memsize_text: &str, vm_text: &str) -> Option<u64> {
    let stat = parse_vm_stat(vm_text)?;
    let used = used_memory_bytes(&stat);
    Some(match parse_memsize(memsize_text) {
        Some(total) => used.min(total),
        None => used,
    })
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

pub(crate) fn items_from_processes(
    rows: &[ProcessRow],
    query: &TopQuery,
    stats: &HostStats,
) -> Vec<SearchItem> {
    let selected = select_rows(rows, query);
    let mut items = Vec::with_capacity(selected.len() + 1);
    if query.filter.trim().is_empty() {
        items.push(system_summary_item(rows, query.sort, stats));
    }
    for (index, row) in selected.iter().enumerate() {
        items.push(process_item(
            row,
            query.sort,
            PROCESS_SCORE_BASE - index as i64,
        ));
    }
    items
}

pub(crate) fn system_summary_item(
    rows: &[ProcessRow],
    sort: SortMode,
    stats: &HostStats,
) -> SearchItem {
    let input = SummaryInput {
        cpu_percent: total_cpu(rows),
        load: stats.load,
        memory_bytes: summary_memory(rows, stats),
        sort,
    };
    util::draft_item(ItemDraft {
        id: "process-manager:summary".to_owned(),
        title: format_system_title(rows.len()),
        subtitle: format_system_subtitle(&input),
        kind: ItemKind::SystemCommand,
        icon_key: "process".to_owned(),
        path: None,
        preview_text: Some(format_system_preview(&input, rows.len())),
        badge: Some(sort_badge(sort).to_owned()),
        score: SUMMARY_SCORE,
        primary: ItemAction::CompleteQuery {
            query: sort_switch_query(sort).to_owned(),
        },
        secondary: vec![util::named(
            "switch-sort",
            sort_switch_label(sort),
            "↩",
            ItemAction::CompleteQuery {
                query: sort_switch_query(sort).to_owned(),
            },
        )],
    })
}

fn query_from_context(ctx: &QueryContext) -> TopQuery {
    let text = util::search_text(ctx);
    if util::normalized_trigger(ctx).is_none() && matches_global_query(text) {
        return TopQuery {
            sort: global_sort_mode(text),
            filter: String::new(),
        };
    }
    parse_top_query(text)
}

fn global_sort_mode(query: &str) -> SortMode {
    let normalized = normalize_global(query);
    if normalized.contains("内存") || normalized.contains("mem") {
        SortMode::Memory
    } else {
        SortMode::Cpu
    }
}

fn normalize_global(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn split_head(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

fn sort_mode_keyword(token: &str) -> Option<SortMode> {
    match token.to_ascii_lowercase().as_str() {
        "cpu" => Some(SortMode::Cpu),
        "mem" | "ram" | "memory" | "内存" => Some(SortMode::Memory),
        "pid" => Some(SortMode::Pid),
        _ => None,
    }
}

fn select_rows(rows: &[ProcessRow], query: &TopQuery) -> Vec<ProcessRow> {
    let mut scorer = util::Scorer::new(&query.filter);
    let mut matched = Vec::new();
    for row in rows {
        let display = process_display_name(&row.command);
        let basename = process_basename(&row.command);
        let pid = row.pid.to_string();
        if scorer
            .score(&[
                display.as_str(),
                basename.as_str(),
                row.command.as_str(),
                row.user.as_str(),
                pid.as_str(),
            ])
            .is_some()
        {
            matched.push(row.clone());
        }
    }
    sort_rows(&mut matched, query.sort);
    matched.truncate(MAX_PROCESS_ROWS);
    matched
}

fn sort_rows(rows: &mut [ProcessRow], mode: SortMode) {
    match mode {
        SortMode::Cpu => rows.sort_by(|left, right| {
            right
                .cpu
                .total_cmp(&left.cpu)
                .then(right.rss_kb.cmp(&left.rss_kb))
                .then(left.pid.cmp(&right.pid))
        }),
        SortMode::Memory => rows.sort_by(|left, right| {
            right
                .rss_kb
                .cmp(&left.rss_kb)
                .then(right.cpu.total_cmp(&left.cpu))
                .then(left.pid.cmp(&right.pid))
        }),
        SortMode::Pid => rows.sort_by_key(|row| row.pid),
    }
}

fn process_item(row: &ProcessRow, sort: SortMode, score: i64) -> SearchItem {
    let title = process_display_name(&row.command);
    let path = process_item_path(&row.command);
    let pid = row.pid.to_string();
    let (primary, secondary) = process_actions(row, path.as_deref());
    util::draft_item(ItemDraft {
        id: format!("process-manager:{pid}"),
        title,
        subtitle: process_subtitle(row),
        kind: ItemKind::SystemCommand,
        icon_key: "process".to_owned(),
        path,
        preview_text: Some(process_preview(row)),
        badge: Some(process_badge(row, sort)),
        score,
        primary,
        secondary,
    })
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
) -> (ItemAction, Vec<spark_core::NamedAction>) {
    let pid = row.pid.to_string();
    let protected = pid_is_protected(row.pid);
    let stopped = is_stopped(&row.state);
    let primary = if protected {
        ItemAction::CopyText { text: pid.clone() }
    } else if stopped && !cfg!(windows) {
        execute_action("cont", &pid)
    } else {
        execute_action("term", &pid)
    };
    let mut secondary = Vec::new();
    if !protected {
        secondary.push(util::named(
            "force-kill",
            "Force Kill (SIGKILL)",
            "⌘⌫",
            execute_action("kill", &pid),
        ));
        if !cfg!(windows) && stopped {
            secondary.push(util::named(
                "resume",
                "Resume (SIGCONT)",
                "⌘.",
                execute_action("cont", &pid),
            ));
        } else if !cfg!(windows) {
            secondary.push(util::named(
                "suspend",
                "Suspend (SIGSTOP)",
                "⌘.",
                execute_action("stop", &pid),
            ));
        }
    }
    secondary.push(util::named(
        "copy-pid",
        "Copy PID",
        "⌘C",
        ItemAction::CopyText { text: pid },
    ));
    secondary.push(util::named(
        "copy-command",
        "Copy Command",
        "⇧⌘C",
        ItemAction::CopyText {
            text: row.command.clone(),
        },
    ));
    if let Some(path) = path
        && Path::new(path).is_absolute()
        && Path::new(path).exists()
    {
        secondary.push(util::named(
            "reveal",
            "Reveal in Finder",
            "⌘R",
            ItemAction::RevealInFinder {
                path: path.to_owned(),
            },
        ));
    }
    (primary, secondary)
}

fn execute_action(action_id: &str, pid: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: action_id.to_owned(),
        payload: pid.to_owned(),
    }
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

fn sort_hint(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "Sort: CPU (type `top mem` for RAM)",
        SortMode::Memory => "Sort: Memory (type `top cpu` for CPU)",
        SortMode::Pid => "Sort: PID (type `top cpu` for CPU)",
    }
}

fn sort_badge(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "CPU",
        SortMode::Memory => "MEM",
        SortMode::Pid => "PID",
    }
}

fn sort_switch_query(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "top mem ",
        SortMode::Memory | SortMode::Pid => "top cpu ",
    }
}

fn sort_switch_label(sort: SortMode) -> &'static str {
    match sort {
        SortMode::Cpu => "Sort by Memory",
        SortMode::Memory | SortMode::Pid => "Sort by CPU",
    }
}

fn parse_pid(payload: &str) -> anyhow::Result<u32> {
    payload
        .trim()
        .parse::<u32>()
        .map_err(|_| anyhow::anyhow!("invalid pid"))
}

fn pid_is_protected(pid: u32) -> bool {
    pid <= 1 || pid == std::process::id()
}

fn plan_signal(action_id: &str, pid: u32) -> anyhow::Result<(&'static str, String)> {
    #[cfg(windows)]
    {
        return windows_plan_signal(action_id, pid);
    }
    #[cfg(not(windows))]
    {
        let planned = match action_id {
            "term" => ("TERM", format!("Sent SIGTERM to PID {pid}")),
            "kill" => ("KILL", format!("Sent SIGKILL to PID {pid}")),
            "stop" => ("STOP", format!("Suspended PID {pid} (SIGSTOP)")),
            "cont" => ("CONT", format!("Resumed PID {pid} (SIGCONT)")),
            other => anyhow::bail!("unsupported process action `{other}`"),
        };
        Ok(planned)
    }
}

fn parse_page_size(line: &str) -> Option<u64> {
    let marker = "page size of ";
    let start = line.find(marker)? + marker.len();
    let digits: String = line[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

fn parse_labeled_count(line: &str) -> Option<(String, u64)> {
    let (name, raw) = line.split_once(':')?;
    let name = name.trim().trim_matches('"').to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    let digits: String = raw.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    Some((name, digits.parse().ok()?))
}

async fn collect_host_stats(cancel: &CancellationToken) -> HostStats {
    match util::host_os() {
        HostOs::Macos => collect_macos_stats(cancel).await,
        HostOs::Linux => collect_linux_stats(cancel).await,
        HostOs::Windows => HostStats::default(),
    }
}

async fn collect_macos_stats(cancel: &CancellationToken) -> HostStats {
    let mem_cmd = ShellCommand::new("sysctl", ["-n", "hw.memsize"]);
    let vm_cmd = ShellCommand::new("vm_stat", Vec::<String>::new());
    let load_cmd = ShellCommand::new("sysctl", ["-n", "vm.loadavg"]);
    let (mem, vm, load) = tokio::join!(
        util::run_command(&mem_cmd, cancel),
        util::run_command(&vm_cmd, cancel),
        util::run_command(&load_cmd, cancel),
    );
    let memory_bytes = match (&mem, &vm) {
        (Ok(mem), Ok(vm)) if mem.ok && vm.ok => memory_from_sources(&mem.stdout, &vm.stdout),
        _ => None,
    };
    let load = load
        .ok()
        .filter(|output| output.ok)
        .and_then(|output| parse_loadavg(&output.stdout));
    HostStats { load, memory_bytes }
}

async fn collect_linux_stats(cancel: &CancellationToken) -> HostStats {
    util::blocking(cancel, || HostStats {
        load: std::fs::read_to_string("/proc/loadavg")
            .ok()
            .as_deref()
            .and_then(parse_loadavg),
        memory_bytes: std::fs::read_to_string("/proc/meminfo")
            .ok()
            .as_deref()
            .and_then(parse_meminfo_used),
    })
    .await
    .unwrap_or_default()
}

fn parse_meminfo_used(text: &str) -> Option<u64> {
    let mut total = None;
    let mut available = None;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(value) = parts.next().and_then(|raw| raw.parse::<u64>().ok()) else {
            continue;
        };
        let bytes = value.saturating_mul(1024);
        match key {
            "MemTotal:" => total = Some(bytes),
            "MemAvailable:" => available = Some(bytes),
            _ => {}
        }
    }
    Some(total?.saturating_sub(available.unwrap_or(0)))
}

fn guide_item(title: &str, detail: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "process-manager:error".to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(detail.trim(), 160),
        kind: ItemKind::SystemCommand,
        icon_key: "process".to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(any(test, windows))]
pub(crate) fn parse_tasklist_csv(text: &str) -> Vec<ProcessRow> {
    text.lines().filter_map(parse_tasklist_line).collect()
}

#[cfg(any(test, windows))]
fn parse_tasklist_line(line: &str) -> Option<ProcessRow> {
    let line = line.trim().trim_end_matches('\r');
    if line.is_empty() {
        return None;
    }
    let fields = parse_csv_record(line)?;
    if fields.len() < 5 || fields[0].eq_ignore_ascii_case("image name") {
        return None;
    }
    let command = fields[0].trim().to_owned();
    if command.is_empty() {
        return None;
    }
    let pid = fields[1].trim().parse::<u32>().ok()?;
    Some(ProcessRow {
        pid,
        ppid: 0,
        user: fields[2].trim().to_owned(),
        cpu: 0.0,
        pmem: 0.0,
        rss_kb: parse_tasklist_memory(&fields[4]),
        etime: String::new(),
        state: "R".to_owned(),
        command,
    })
}

#[cfg(any(test, windows))]
fn parse_csv_record(line: &str) -> Option<Vec<String>> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    let mut saw_field = false;
    while let Some(ch) = chars.next() {
        saw_field = true;
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' => in_quotes = true,
            ',' => fields.push(std::mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    if in_quotes {
        return None;
    }
    if saw_field {
        fields.push(current);
    }
    Some(fields)
}

#[cfg(any(test, windows))]
fn parse_tasklist_memory(text: &str) -> u64 {
    let mut number = String::new();
    let mut unit = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
        } else if ch.is_ascii_alphabetic() {
            unit.push(ch.to_ascii_uppercase());
        }
    }
    let value = number.parse::<u64>().unwrap_or(0);
    match unit.as_str() {
        "B" => value / 1024,
        "M" | "MB" => value.saturating_mul(1024),
        "G" | "GB" => value.saturating_mul(1024 * 1024),
        _ => value,
    }
}

#[cfg(any(test, windows))]
pub(crate) fn windows_signal_command(pid: u32, signal: &str) -> ShellCommand {
    let pid = pid.to_string();
    if signal == "KILL" {
        ShellCommand::new("taskkill", ["/F", "/PID", pid.as_str()])
    } else {
        ShellCommand::new("taskkill", ["/PID", pid.as_str()])
    }
}

#[cfg(any(test, windows))]
pub(crate) fn windows_plan_signal(
    action_id: &str,
    pid: u32,
) -> anyhow::Result<(&'static str, String)> {
    match action_id {
        "term" => Ok(("TERM", format!("Stopped PID {pid}"))),
        "kill" => Ok(("KILL", format!("Force killed PID {pid}"))),
        "stop" | "cont" => anyhow::bail!(
            "suspend and resume are not supported on Windows (use end task or force kill)"
        ),
        other => anyhow::bail!("unsupported process action `{other}`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gib(value: f64) -> u64 {
        (value * 1024.0 * 1024.0 * 1024.0).round() as u64
    }

    #[allow(clippy::too_many_arguments)]
    fn row(
        pid: u32,
        ppid: u32,
        user: &str,
        cpu: f64,
        pmem: f64,
        rss_kb: u64,
        state: &str,
        command: &str,
    ) -> ProcessRow {
        ProcessRow {
            pid,
            ppid,
            user: user.to_owned(),
            cpu,
            pmem,
            rss_kb,
            etime: "01:24:10".to_owned(),
            state: state.to_owned(),
            command: command.to_owned(),
        }
    }

    fn vscode_command() -> &'static str {
        "/Applications/Visual Studio Code.app/Contents/MacOS/Electron --type=renderer"
    }

    #[test]
    fn parses_ps_rows_with_spaced_commands_and_app_bundles() {
        let sample = "\
  501     1 alice  42.3   1.2 389120 01:24:10 S    /Applications/Visual Studio Code.app/Contents/MacOS/Electron --type=renderer
   80     1 root       1.0   0.2 102400 20818-14:46:02 Ss   /usr/libexec/logd
  900     1 alice   0.0   0.0   2048 00:00:02 Z    (chrome)
";
        let rows = parse_ps_output(sample);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].pid, 501);
        assert_eq!(rows[0].ppid, 1);
        assert_eq!(rows[0].user, "alice");
        assert!((rows[0].cpu - 42.3).abs() < 0.001);
        assert!((rows[0].pmem - 1.2).abs() < 0.001);
        assert_eq!(rows[0].rss_kb, 389120);
        assert_eq!(rows[0].etime, "01:24:10");
        assert_eq!(rows[0].state, "S");
        assert_eq!(rows[0].command, vscode_command());
        assert_eq!(rows[1].etime, "20818-14:46:02");
        assert_eq!(rows[1].state, "Ss");
        assert_eq!(process_basename(vscode_command()), "Electron");
        assert_eq!(process_display_name(vscode_command()), "Visual Studio Code");
        assert_eq!(
            app_bundle_path(vscode_command()).as_deref(),
            Some("/Applications/Visual Studio Code.app")
        );
        assert_eq!(
            process_item_path(vscode_command()).as_deref(),
            Some("/Applications/Visual Studio Code.app")
        );
        assert_eq!(process_basename("sleep 10"), "sleep");
        let chrome = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=gpu";
        assert_eq!(process_basename(chrome), "Google Chrome");
        assert_eq!(
            app_bundle_path(chrome).as_deref(),
            Some("/Applications/Google Chrome.app")
        );
        assert_eq!(process_display_name(chrome), "Google Chrome");
        assert!(app_bundle_path("sleep 10").is_none());
        assert!(process_item_path("/usr/libexec/logd").as_deref() == Some("/usr/libexec/logd"));
    }

    #[test]
    fn sorts_by_cpu_memory_and_pid_and_filters_fuzzily() {
        let rows = vec![
            row(10, 1, "me", 5.0, 0.1, 1_000, "S", "cmd-a"),
            row(12, 1, "me", 5.0, 0.2, 2_000, "S", "cmd-b"),
            row(11, 1, "zz-user", 5.0, 0.2, 2_000, "R", "cmd-c"),
            row(
                501,
                1,
                "alice",
                42.3,
                1.2,
                389_120,
                "S",
                vscode_command(),
            ),
            row(
                700,
                1,
                "alice",
                3.0,
                8.0,
                2_097_152,
                "R",
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome --type=gpu",
            ),
        ];

        let cpu = select_rows(&rows, &parse_top_query("cpu"));
        assert_eq!(
            cpu.iter().map(|row| row.pid).collect::<Vec<_>>(),
            vec![501, 11, 12, 10, 700]
        );

        let memory = select_rows(&rows, &parse_top_query("mem"));
        assert_eq!(memory[0].pid, 700);
        assert_eq!(memory[1].pid, 501);

        let by_pid = select_rows(&rows, &parse_top_query("pid"));
        assert_eq!(
            by_pid.iter().map(|row| row.pid).collect::<Vec<_>>(),
            vec![10, 11, 12, 501, 700]
        );

        let chrome = select_rows(&rows, &parse_top_query("mem chrome"));
        assert_eq!(chrome.len(), 1);
        assert_eq!(chrome[0].pid, 700);

        let code = select_rows(&rows, &parse_top_query("code"));
        assert_eq!(code.len(), 1);
        assert_eq!(code[0].pid, 501);

        let by_user = select_rows(&rows, &parse_top_query("zz-user"));
        assert_eq!(by_user.len(), 1);
        assert_eq!(by_user[0].pid, 11);

        let by_args = select_rows(&rows, &parse_top_query("renderer"));
        assert_eq!(by_args.len(), 1);
        assert_eq!(by_args[0].pid, 501);

        let by_numeric_pid = select_rows(&rows, &parse_top_query("1234"));
        assert!(by_numeric_pid.is_empty());
        let found_pid = select_rows(&rows, &parse_top_query("501"));
        assert_eq!(found_pid.len(), 1);

        let mut many = Vec::new();
        for pid in 1..=45 {
            many.push(row(
                pid,
                1,
                "me",
                f64::from(pid),
                0.1,
                u64::from(pid) * 10,
                "S",
                "worker",
            ));
        }
        let capped = select_rows(&many, &parse_top_query(""));
        assert_eq!(capped.len(), 40);
        assert_eq!(capped[0].pid, 45);
        assert_eq!(capped[39].pid, 6);
    }

    #[test]
    fn parses_top_query_modes() {
        assert_eq!(
            parse_top_query(""),
            TopQuery {
                sort: SortMode::Cpu,
                filter: String::new(),
            }
        );
        assert_eq!(
            parse_top_query("cpu"),
            TopQuery {
                sort: SortMode::Cpu,
                filter: String::new(),
            }
        );
        assert_eq!(
            parse_top_query("  CPU   Chrome Helper  "),
            TopQuery {
                sort: SortMode::Cpu,
                filter: "Chrome Helper".to_owned(),
            }
        );
        assert_eq!(
            parse_top_query("mem chrome"),
            TopQuery {
                sort: SortMode::Memory,
                filter: "chrome".to_owned(),
            }
        );
        for keyword in ["ram", "memory", "内存"] {
            assert_eq!(parse_top_query(keyword).sort, SortMode::Memory, "{keyword}");
            assert!(parse_top_query(keyword).filter.is_empty(), "{keyword}");
        }
        assert_eq!(
            parse_top_query("内存 chrome"),
            TopQuery {
                sort: SortMode::Memory,
                filter: "chrome".to_owned(),
            }
        );
        assert_eq!(
            parse_top_query("pid"),
            TopQuery {
                sort: SortMode::Pid,
                filter: String::new(),
            }
        );
        assert_eq!(
            parse_top_query("pid 1234"),
            TopQuery {
                sort: SortMode::Pid,
                filter: "1234".to_owned(),
            }
        );
        assert_eq!(
            parse_top_query("1234"),
            TopQuery {
                sort: SortMode::Cpu,
                filter: "1234".to_owned(),
            }
        );
    }

    #[test]
    fn formats_vm_stat_loadavg_and_system_summary() {
        let sample = "\
Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                               1000.
Pages active:                             2000.
Pages inactive:                           3000.
Pages speculative:                         400.
Pages wired down:                          500.
Pages occupied by compressor:              600.
";
        let vm = parse_vm_stat(sample).expect("vm_stat");
        assert_eq!(vm.page_size, 16384);
        assert_eq!(vm.pages_free, 1000);
        assert_eq!(vm.pages_active, 2000);
        assert_eq!(vm.pages_inactive, 3000);
        assert_eq!(vm.pages_speculative, 400);
        assert_eq!(vm.pages_wired, 500);
        assert_eq!(vm.pages_compressor, 600);
        assert_eq!(used_memory_bytes(&vm), (2000 + 500 + 600) * 16384);
        assert_eq!(
            memory_from_sources("17179869184", sample),
            Some(used_memory_bytes(&vm))
        );
        assert!(parse_vm_stat("not a stat").is_none());

        assert_eq!(
            parse_loadavg("{ 2.14 1.98 1.85 }"),
            Some([2.14, 1.98, 1.85])
        );
        assert_eq!(
            parse_loadavg("2.14 1.98 1.85 1/234 5678"),
            Some([2.14, 1.98, 1.85])
        );
        assert!(parse_loadavg("nope").is_none());

        let memory_bytes = gib(14.2);
        assert_eq!(format_memory_bytes(memory_bytes), "14.2 GB");
        assert_eq!(format_memory_bytes(380 * 1024 * 1024), "380 MB");
        assert_eq!(format_memory_bytes(gib(1.42)), "1.42 GB");

        let subtitle = format_system_subtitle(&SummaryInput {
            cpu_percent: "34.2".parse().unwrap(),
            load: Some([2.14, 1.98, 1.85]),
            memory_bytes: Some(memory_bytes),
            sort: SortMode::Cpu,
        });
        assert_eq!(
            subtitle,
            "CPU 34.2% · Load 2.14 1.98 1.85 · Top Memory 14.2 GB · Sort: CPU (type `top mem` for RAM)"
        );
        assert_eq!(format_system_title(412), "System Activity · 412 Processes");
        let memory_subtitle = format_system_subtitle(&SummaryInput {
            cpu_percent: 1.0,
            load: None,
            memory_bytes: Some(380 * 1024 * 1024),
            sort: SortMode::Memory,
        });
        assert_eq!(
            memory_subtitle,
            "CPU 1.0% · Top Memory 380 MB · Sort: Memory (type `top cpu` for CPU)"
        );
    }

    #[test]
    fn builds_summary_and_rich_process_rows() {
        let rows = vec![
            row(
                501,
                44,
                "alice",
                42.3,
                1.2,
                389_120,
                "S",
                vscode_command(),
            ),
            row(80, 1, "root", 1.0, 0.4, 204_800, "T", "/bin/sleep 10"),
            row(3, 1, "root", 0.5, 0.1, 4_096, "Z", "(orphan)"),
        ];
        let stats = HostStats {
            load: Some([2.14, 1.98, 1.85]),
            memory_bytes: Some(gib(14.2)),
        };
        let items = items_from_processes(&rows, &parse_top_query(""), &stats);
        assert_eq!(items[0].title, "System Activity · 3 Processes");
        assert_eq!(items[0].badge.as_deref(), Some("CPU"));
        assert!(items[0].subtitle.contains("CPU 43.8%"));
        assert!(items[0].subtitle.contains("Load 2.14 1.98 1.85"));
        assert!(items[0].subtitle.contains("Top Memory 14.2 GB"));
        assert!(
            items[0]
                .subtitle
                .contains("Sort: CPU (type `top mem` for RAM)")
        );
        assert!(matches!(
            &items[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "top mem "
        ));

        let code = items
            .iter()
            .find(|item| item.id == "process-manager:501")
            .unwrap();
        assert_eq!(code.title, "Visual Studio Code");
        assert_eq!(code.badge.as_deref(), Some("42.3% CPU"));
        assert_eq!(
            code.subtitle,
            "PID 501 · 380 MB (1.2%) · 42.3% CPU · alice · 01:24:10"
        );
        assert_eq!(
            code.path.as_deref(),
            Some("/Applications/Visual Studio Code.app")
        );
        let preview = code.preview_text.as_deref().unwrap();
        assert!(preview.contains("**Visual Studio Code**"));
        assert!(preview.contains("- **PID:** 501"));
        assert!(preview.contains("- **PPID:** 44"));
        assert!(preview.contains("- **User:** alice"));
        assert!(preview.contains("- **State:** Sleeping"));
        assert!(preview.contains("- **CPU:** 42.3%"));
        assert!(preview.contains("- **Memory:** 380 MB (1.2%)"));
        assert!(preview.contains("- **Uptime:** 01:24:10"));
        assert!(preview.contains(
            "```\n/Applications/Visual Studio Code.app/Contents/MacOS/Electron --type=renderer\n```"
        ));
        assert!(matches!(
            &code.primary_action,
            ItemAction::ExecutePlugin { action_id, payload, .. }
                if action_id == "term" && payload == "501"
        ));
        assert_eq!(code.secondary_actions[0].label, "Force Kill (SIGKILL)");
        #[cfg(not(windows))]
        {
            assert_eq!(code.secondary_actions[1].label, "Suspend (SIGSTOP)");
            assert_eq!(code.secondary_actions[2].label, "Copy PID");
            assert_eq!(code.secondary_actions[3].label, "Copy Command");
        }
        #[cfg(windows)]
        {
            assert!(code.secondary_actions.iter().all(|action| {
                !action.label.contains("SIGSTOP") && !action.label.contains("SIGCONT")
            }));
            assert_eq!(code.secondary_actions[1].label, "Copy PID");
            assert_eq!(code.secondary_actions[2].label, "Copy Command");
        }
        let bundle = "/Applications/Visual Studio Code.app";
        let revealed = code.secondary_actions.iter().any(|action| {
            matches!(&action.action, ItemAction::RevealInFinder { path } if path == bundle)
        });
        assert_eq!(revealed, Path::new(bundle).exists());

        let memory_items = items_from_processes(&rows, &parse_top_query("mem"), &stats);
        assert_eq!(memory_items[0].badge.as_deref(), Some("MEM"));
        assert!(matches!(
            &memory_items[0].primary_action,
            ItemAction::CompleteQuery { query } if query == "top cpu "
        ));
        let chrome_like = memory_items
            .iter()
            .find(|item| item.id == "process-manager:501")
            .unwrap();
        assert_eq!(chrome_like.badge.as_deref(), Some("380 MB"));

        let stopped = items
            .iter()
            .find(|item| item.id == "process-manager:80")
            .unwrap();
        #[cfg(not(windows))]
        {
            assert!(matches!(
                &stopped.primary_action,
                ItemAction::ExecutePlugin { action_id, payload, .. }
                    if action_id == "cont" && payload == "80"
            ));
            assert!(
                stopped
                    .secondary_actions
                    .iter()
                    .any(|action| action.label == "Resume (SIGCONT)")
            );
            assert!(stopped.secondary_actions.iter().any(|action| {
                matches!(&action.action, ItemAction::RevealInFinder { path } if path == "/bin/sleep")
            }));
        }
        #[cfg(windows)]
        {
            assert!(matches!(
                &stopped.primary_action,
                ItemAction::ExecutePlugin { action_id, payload, .. }
                    if action_id == "term" && payload == "80"
            ));
        }
        assert!(
            stopped
                .secondary_actions
                .iter()
                .all(|action| action.label != "Suspend (SIGSTOP)")
        );

        let zombie = items
            .iter()
            .find(|item| item.id == "process-manager:3")
            .unwrap();
        assert!(
            zombie
                .preview_text
                .as_deref()
                .unwrap()
                .contains("**State:** Zombie")
        );

        assert_eq!(decode_state("R"), "Running");
        assert_eq!(decode_state("Ss"), "Sleeping");
        assert_eq!(decode_state("I"), "Sleeping");
        assert_eq!(decode_state("TN"), "Stopped");
        assert_eq!(decode_state("Z"), "Zombie");
        assert!(is_stopped("T"));
        assert!(is_stopped("TN"));
        assert!(!is_stopped("Ss"));
    }

    #[test]
    fn global_queries_are_exact() {
        for query in [
            "top",
            "TOP",
            "  top  ",
            "进程",
            "进程管理",
            "活动监视器",
            "任务管理器",
            "cpu占用",
            "CPU占用",
            "内存占用",
            "activity monitor",
            "Activity   Monitor",
            "process manager",
            "Process Manager",
        ] {
            assert!(matches_global_query(query), "{query}");
        }
        for query in [
            "",
            "stop",
            "topaz",
            "desktop",
            "cpu",
            "内存",
            "activity",
            "process",
            "monitor",
            "chrome",
            "kill",
            "进程管理器",
            "任务",
            "activity monitor extra",
            "my process manager",
        ] {
            assert!(!matches_global_query(query), "{query}");
        }
    }

    #[test]
    fn protected_pids_have_no_signal_actions() {
        let self_pid = std::process::id();
        let rows = vec![
            row(1, 0, "root", 0.1, 0.1, 1024, "Ss", "/sbin/launchd"),
            row(self_pid, 1, "me", 0.2, 0.1, 2048, "S", "spark"),
        ];
        let items = items_from_processes(&rows, &parse_top_query("pid"), &HostStats::default());
        for item in items
            .iter()
            .filter(|item| item.id != "process-manager:summary")
        {
            assert!(
                item.secondary_actions
                    .iter()
                    .all(|action| { !matches!(action.action, ItemAction::ExecutePlugin { .. }) }),
                "{}",
                item.id
            );
            assert!(matches!(item.primary_action, ItemAction::CopyText { .. }));
        }
    }

    #[test]
    fn signal_plan_and_ps_command_match_the_contract() {
        #[cfg(not(windows))]
        {
            let command = ps_command();
            assert_eq!(command.program, "ps");
            assert_eq!(
                command.args,
                [
                    "-axo",
                    "pid=,ppid=,user=,pcpu=,pmem=,rss=,etime=,state=,args="
                ]
            );
            let signal = signal_command(1234, "TERM");
            assert_eq!(signal.program, "/bin/kill");
            assert_eq!(signal.args, ["-TERM", "1234"]);
            assert_eq!(
                plan_signal("term", 1234).unwrap().1,
                "Sent SIGTERM to PID 1234"
            );
            assert_eq!(
                plan_signal("kill", 1234).unwrap().1,
                "Sent SIGKILL to PID 1234"
            );
            assert_eq!(
                plan_signal("stop", 1234).unwrap().1,
                "Suspended PID 1234 (SIGSTOP)"
            );
            assert_eq!(
                plan_signal("cont", 1234).unwrap().1,
                "Resumed PID 1234 (SIGCONT)"
            );
        }
        #[cfg(windows)]
        {
            let command = ps_command();
            assert_eq!(command.program, "tasklist");
            assert_eq!(command.args, ["/FO", "CSV", "/NH"]);
            let signal = signal_command(1234, "TERM");
            assert_eq!(signal.program, "taskkill");
            assert_eq!(signal.args, ["/PID", "1234"]);
            let forced = signal_command(1234, "KILL");
            assert_eq!(forced.args, ["/F", "/PID", "1234"]);
            assert!(
                plan_signal("stop", 1234)
                    .unwrap_err()
                    .to_string()
                    .contains("not supported")
            );
            assert!(
                plan_signal("cont", 1234)
                    .unwrap_err()
                    .to_string()
                    .contains("not supported")
            );
        }
        assert_eq!(META.id, "process-manager");
        assert_eq!(META.trigger, "top");
        assert_eq!(META.debounce_ms, 80);
    }

    #[tokio::test]
    async fn execute_refuses_protected_invalid_unknown_and_canceled() {
        let plugin = ProcessManagerPlugin::new();
        let cancel = CancellationToken::new();

        for forbidden in ["0", "1", &std::process::id().to_string()] {
            let err = plugin
                .run_execute("term", forbidden, &cancel)
                .await
                .expect_err("protected pid must be refused");
            assert!(
                err.to_string().contains("refusing to signal pid"),
                "{err:#}"
            );
        }
        for invalid in ["", "-5", "abc", "999999999999", "1.5"] {
            let err = plugin
                .run_execute("term", invalid, &cancel)
                .await
                .expect_err("invalid pid must be refused");
            assert!(err.to_string().contains("invalid pid"), "{err:#}");
        }
        let err = plugin
            .run_execute("pause", "1234", &cancel)
            .await
            .expect_err("unknown action must fail");
        assert!(
            err.to_string().contains("unsupported process action"),
            "{err:#}"
        );

        let canceled = CancellationToken::new();
        canceled.cancel();
        let err = plugin
            .run_execute("term", "1234", &canceled)
            .await
            .expect_err("canceled call must fail");
        assert!(err.to_string().contains("cancelled"), "{err:#}");

        let ctx = QueryContext {
            generation: 1,
            raw_query: "top".to_owned(),
            trigger: Some("top".to_owned()),
            terms: String::new(),
            limit: 20,
        };
        assert!(plugin.run_query(&ctx, &canceled).await.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_sends_sigterm_without_closing_launcher() {
        let plugin = ProcessManagerPlugin::new();
        let cancel = CancellationToken::new();
        let child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let mut child = child;
        let pid = child.id();
        let outcome = plugin
            .run_execute("term", &pid.to_string(), &cancel)
            .await
            .expect("sigterm");
        assert!(!outcome.close_launcher);
        assert_eq!(
            outcome.toast.as_deref(),
            Some(format!("Sent SIGTERM to PID {pid}").as_str())
        );
        let status = child.wait().expect("wait");
        assert!(!status.success());
    }

    #[test]
    fn parses_linux_meminfo_and_loadavg() {
        let meminfo = "\
MemTotal:       16384000 kB
MemFree:         1000000 kB
MemAvailable:    8000000 kB
Buffers:          100000 kB
";
        assert_eq!(
            parse_meminfo_used(meminfo),
            Some((16_384_000u64 - 8_000_000) * 1024)
        );
        assert_eq!(parse_meminfo_used("MemTotal: 1024 kB\n"), Some(1024 * 1024));
        assert!(parse_meminfo_used("Buffers: 10 kB\n").is_none());
        assert_eq!(
            parse_loadavg("0.15 0.10 0.05 1/234 5678\n"),
            Some([0.15, 0.10, 0.05])
        );
        assert!(parse_loadavg("0.15 0.10\n").is_none());
    }

    #[test]
    fn parses_windows_tasklist_csv_and_rejects_stop() {
        let csv = "\
\"Image Name\",\"PID\",\"Session Name\",\"Session#\",\"Mem Usage\"
\"System Idle Process\",\"0\",\"Services\",\"0\",\"8 K\"
\"chrome.exe\",\"4321\",\"Console\",\"1\",\"123,456 K\"
\"quote \"\"x\"\".exe\",\"77\",\"Console\",\"1\",\"2 M\"
not,a,row
";
        let rows = parse_tasklist_csv(csv);
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert_eq!(rows[0].command, "System Idle Process");
        assert_eq!(rows[0].pid, 0);
        assert_eq!(rows[0].user, "Services");
        assert_eq!(rows[0].rss_kb, 8);
        assert_eq!(rows[0].ppid, 0);
        assert_eq!(rows[0].state, "R");
        assert_eq!(rows[1].pid, 4321);
        assert_eq!(rows[1].rss_kb, 123_456);
        assert_eq!(rows[2].command, "quote \"x\".exe");
        assert_eq!(rows[2].rss_kb, 2 * 1024);
        let term = windows_signal_command(42, "TERM");
        assert_eq!(term.program, "taskkill");
        assert_eq!(term.args, ["/PID", "42"]);
        let kill = windows_signal_command(42, "KILL");
        assert_eq!(kill.args, ["/F", "/PID", "42"]);
        let err = windows_plan_signal("stop", 42).unwrap_err();
        assert!(
            err.to_string().contains("not supported on Windows"),
            "{err}"
        );
        let err = windows_plan_signal("cont", 42).unwrap_err();
        assert!(
            err.to_string().contains("not supported on Windows"),
            "{err}"
        );
        assert_eq!(windows_plan_signal("kill", 42).unwrap().0, "KILL");
        assert!(windows_plan_signal("pause", 42).is_err());
    }
}
