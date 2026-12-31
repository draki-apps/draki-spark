//! Inspect listening ports and terminate the owning process.

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "port-killer",
    name: "Port Killer",
    description: "Inspect listening network ports and terminate processes",
    trigger: "port",
    icon_key: "network",
    accent_hex: "#EF4444",
    category: "Developer",
    placeholder: "Filter by port number (e.g. 3000) or process name",
    debounce_ms: 80,
};

const GLOBAL_KEYWORDS: &[&str] = &[
    "kill port",
    "port killer",
    "端口占用",
    "杀端口",
    "端口号",
    "查看端口",
    "占用端口",
    "ports",
    "port",
    "端口",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PortRow {
    pub port: u16,
    pub pid: u32,
    pub proto: String,
    pub process: String,
    pub user: String,
    pub bind: String,
}

#[derive(Clone, Default)]
pub(crate) struct PortKillerPlugin;

impl PortKillerPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn matches_global_query(query: &str) -> bool {
        matches_global_query(query)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let rows = match discover_ports(cancel).await {
            Ok(rows) => rows,
            Err(err) => {
                if cancel.is_cancelled() {
                    return Vec::new();
                }
                return vec![guide_item(
                    "Unable to list listening ports",
                    &err.to_string(),
                )];
            }
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        items_from_ports(&rows, &query_filter(ctx), ctx.limit)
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
        let force = match action_id {
            "term" => false,
            "kill" => true,
            other => anyhow::bail!("unsupported port action `{other}`"),
        };
        let command = signal_command(pid, force);
        let output = util::run_command(&command, cancel).await?;
        if !output.ok {
            return Err(util::command_error(&command.program, &output));
        }
        Ok(util::outcome(termination_toast(force, pid), false))
    }
}

impl BuiltinPlugin for PortKillerPlugin {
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
    let normalized = normalize_ws(query).to_ascii_lowercase();
    match keyword_tail(&normalized) {
        Some(rest) => rest.is_empty() || rest.chars().all(|ch| ch.is_ascii_digit()),
        None => false,
    }
}

pub(crate) fn signal_command(pid: u32, force: bool) -> ShellCommand {
    let pid_text = pid.to_string();
    #[cfg(windows)]
    {
        if force {
            ShellCommand::new("taskkill", ["/F", "/PID", pid_text.as_str()])
        } else {
            ShellCommand::new("taskkill", ["/PID", pid_text.as_str()])
        }
    }
    #[cfg(not(windows))]
    {
        let signal = if force { "-KILL" } else { "-TERM" };
        ShellCommand::new("kill", [signal, pid_text.as_str()])
    }
}

#[cfg(any(test, target_os = "macos"))]
pub(crate) fn lsof_command() -> ShellCommand {
    ShellCommand::new("lsof", ["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP"])
}

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn ss_command() -> ShellCommand {
    ShellCommand::new("ss", ["-tlnpH"])
}

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn lsof_fallback_command() -> ShellCommand {
    ShellCommand::new("lsof", ["-nP", "-iTCP", "-sTCP:LISTEN"])
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn netstat_command() -> ShellCommand {
    ShellCommand::new("netstat", ["-ano", "-p", "TCP"])
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn tasklist_command() -> ShellCommand {
    ShellCommand::new("tasklist", ["/FO", "CSV", "/NH"])
}

#[cfg(target_os = "macos")]
async fn discover_ports(cancel: &CancellationToken) -> anyhow::Result<Vec<PortRow>> {
    let command = lsof_command();
    let output = util::run_command(&command, cancel).await?;
    if !output.ok {
        return Err(util::command_error(&command.program, &output));
    }
    Ok(parse_lsof_output(&output.stdout))
}

#[cfg(target_os = "linux")]
async fn discover_ports(cancel: &CancellationToken) -> anyhow::Result<Vec<PortRow>> {
    let ss = ss_command();
    match util::run_command(&ss, cancel).await {
        Ok(output) if output.ok => Ok(parse_ss_output(&output.stdout)),
        Ok(_) => {
            if cancel.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            discover_with_lsof(cancel).await
        }
        Err(err) => {
            let message = err.to_string();
            if cancel.is_cancelled()
                || message.contains("cancelled")
                || message.contains("timed out")
            {
                return Err(err);
            }
            discover_with_lsof(cancel).await
        }
    }
}

#[cfg(target_os = "linux")]
async fn discover_with_lsof(cancel: &CancellationToken) -> anyhow::Result<Vec<PortRow>> {
    let fallback = lsof_fallback_command();
    let output = util::run_command(&fallback, cancel).await?;
    if !output.ok {
        return Err(util::command_error(&fallback.program, &output));
    }
    Ok(parse_lsof_output(&output.stdout))
}

#[cfg(target_os = "windows")]
async fn discover_ports(cancel: &CancellationToken) -> anyhow::Result<Vec<PortRow>> {
    let command = netstat_command();
    let output = util::run_command(&command, cancel).await?;
    if !output.ok {
        return Err(util::command_error(&command.program, &output));
    }
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let tasklist = tasklist_command();
    let names = match util::run_command(&tasklist, cancel).await {
        Ok(output) if output.ok => output.stdout,
        _ => String::new(),
    };
    Ok(parse_netstat_output(&output.stdout, &names))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
async fn discover_ports(cancel: &CancellationToken) -> anyhow::Result<Vec<PortRow>> {
    let _ = cancel;
    Ok(Vec::new())
}

#[cfg(any(test, target_os = "macos", target_os = "linux"))]
pub(crate) fn parse_lsof_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().filter_map(parse_lsof_line))
}

#[cfg(any(test, target_os = "macos", target_os = "linux"))]
fn parse_lsof_line(line: &str) -> Option<PortRow> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 5 {
        return None;
    }
    let pid = tokens[1].parse::<u32>().ok()?;
    let user = tokens[2].to_owned();
    let proto_idx = tokens.iter().enumerate().skip(3).find_map(|(idx, token)| {
        if token.eq_ignore_ascii_case("TCP") || token.eq_ignore_ascii_case("UDP") {
            Some(idx)
        } else {
            None
        }
    })?;
    let proto = canonical_proto(tokens[proto_idx]);
    let name = tokens[proto_idx + 1..].join(" ");
    if !endpoint_is_listener(&proto, &name) {
        return None;
    }
    let (bind, port) = split_host_port(name.split_whitespace().next().unwrap_or(&name))?;
    let process = decode_lsof_command(tokens[0]);
    Some(PortRow {
        port,
        pid,
        proto,
        process,
        user,
        bind,
    })
}

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn parse_ss_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().flat_map(parse_ss_line))
}

#[cfg(any(test, target_os = "linux"))]
fn parse_ss_line(line: &str) -> Vec<PortRow> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("State") {
        return Vec::new();
    }
    let head = line.split("users:").next().unwrap_or(line);
    let tokens: Vec<&str> = head.split_whitespace().collect();
    if tokens.len() < 4 || !tokens[0].eq_ignore_ascii_case("LISTEN") {
        return Vec::new();
    }
    let Some((bind, port)) = split_host_port(tokens[3]) else {
        return Vec::new();
    };
    let users = parse_ss_users(line);
    if users.is_empty() {
        return vec![PortRow {
            port,
            pid: 0,
            proto: "TCP".to_owned(),
            process: "unknown".to_owned(),
            user: String::new(),
            bind,
        }];
    }
    users
        .into_iter()
        .map(|(process, pid)| PortRow {
            port,
            pid,
            proto: "TCP".to_owned(),
            process,
            user: String::new(),
            bind: bind.clone(),
        })
        .collect()
}

#[cfg(any(test, target_os = "linux"))]
fn parse_ss_users(text: &str) -> Vec<(String, u32)> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("pid=") {
        let name = process_name_before_pid(&rest[..start]);
        let after = &rest[start + 4..];
        let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let (Some(process), Ok(pid)) = (name, digits.parse::<u32>()) {
            found.push((process, pid));
        }
        let advance = 4 + digits.len().max(1);
        rest = &rest[start + advance..];
    }
    found
}

#[cfg(any(test, target_os = "linux"))]
fn process_name_before_pid(before: &str) -> Option<String> {
    let trimmed = before.trim_end().strip_suffix(',')?.trim_end();
    let trimmed = trimmed.strip_suffix('"')?;
    let start = trimmed.rfind('"')?;
    let name = trimmed[start + 1..].trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

#[cfg(any(test, target_os = "windows"))]
pub(crate) fn parse_netstat_output(netstat: &str, tasklist: &str) -> Vec<PortRow> {
    let mut rows: Vec<PortRow> = netstat.lines().filter_map(parse_netstat_line).collect();
    if !tasklist.trim().is_empty() {
        apply_process_names(&mut rows, &parse_tasklist_names(tasklist));
    }
    finish(rows)
}

#[cfg(any(test, target_os = "windows"))]
fn parse_netstat_line(line: &str) -> Option<PortRow> {
    let line = line.trim().trim_end_matches('\r');
    if line.is_empty() || line.starts_with("Active") || line.starts_with("Proto") {
        return None;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 4 {
        return None;
    }
    let proto = canonical_proto(tokens[0]);
    if proto != "TCP" && proto != "UDP" {
        return None;
    }
    let state_idx = tokens.iter().position(|token| is_listening_state(token))?;
    let pid = tokens.get(state_idx + 1)?.parse::<u32>().ok()?;
    let (bind, port) = split_host_port(tokens[1])?;
    Some(PortRow {
        port,
        pid,
        proto,
        process: "unknown".to_owned(),
        user: String::new(),
        bind,
    })
}

#[cfg(any(test, target_os = "windows"))]
fn parse_tasklist_names(text: &str) -> std::collections::BTreeMap<u32, String> {
    let mut names = std::collections::BTreeMap::new();
    for line in text.lines() {
        let line = line.trim().trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let Some(fields) = parse_csv_record(line) else {
            continue;
        };
        if fields.len() < 2 || fields[0].eq_ignore_ascii_case("image name") {
            continue;
        }
        let Ok(pid) = fields[1].trim().parse::<u32>() else {
            continue;
        };
        names.insert(pid, normalize_image_name(&fields[0]));
    }
    names
}

#[cfg(any(test, target_os = "windows"))]
fn apply_process_names(rows: &mut [PortRow], names: &std::collections::BTreeMap<u32, String>) {
    for row in rows {
        if let Some(process) = names.get(&row.pid) {
            row.process = process.clone();
        }
    }
}

#[cfg(any(test, target_os = "windows"))]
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

#[cfg(any(test, target_os = "windows"))]
fn normalize_image_name(name: &str) -> String {
    let trimmed = name.trim();
    let lower = trimmed.to_ascii_lowercase();
    let stripped = lower
        .strip_suffix(".exe")
        .map(|without| &trimmed[..without.len()])
        .unwrap_or(trimmed)
        .trim();
    if stripped.is_empty() {
        "unknown".to_owned()
    } else {
        stripped.to_owned()
    }
}

fn finish(rows: impl IntoIterator<Item = PortRow>) -> Vec<PortRow> {
    sort_rows(dedup_ports(rows))
}

fn dedup_ports(rows: impl IntoIterator<Item = PortRow>) -> Vec<PortRow> {
    let mut merged = Vec::new();
    for row in rows {
        if let Some(existing) = merged.iter_mut().find(|item| same_socket(item, &row)) {
            merge_row(existing, row);
        } else {
            merged.push(row);
        }
    }
    merged
}

fn same_socket(left: &PortRow, right: &PortRow) -> bool {
    left.port == right.port
        && left.pid == right.pid
        && left.proto.eq_ignore_ascii_case(&right.proto)
}

fn merge_row(existing: &mut PortRow, incoming: PortRow) {
    if bind_rank(&incoming.bind) < bind_rank(&existing.bind) {
        existing.bind = incoming.bind;
    }
    if is_unknown(&existing.process) && !is_unknown(&incoming.process) {
        existing.process = incoming.process;
    }
    if existing.user.trim().is_empty() && !incoming.user.trim().is_empty() {
        existing.user = incoming.user;
    }
}

fn bind_rank(bind: &str) -> u8 {
    let trimmed = bind.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(trimmed);
    match inner {
        "*" | "0.0.0.0" | "::" | "" => 0,
        _ => 1,
    }
}

fn sort_rows(mut rows: Vec<PortRow>) -> Vec<PortRow> {
    rows.sort_by(|left, right| {
        left.port
            .cmp(&right.port)
            .then(left.proto.cmp(&right.proto))
            .then(left.pid.cmp(&right.pid))
            .then(left.bind.cmp(&right.bind))
    });
    rows
}

fn split_host_port(endpoint: &str) -> Option<(String, u16)> {
    let endpoint = endpoint.trim();
    let local = endpoint.split("->").next()?.trim();
    if local.starts_with('[') {
        let end = local.find("]:")?;
        let host = &local[1..end];
        if host.is_empty() {
            return None;
        }
        let port = local.get(end + 2..)?.parse::<u16>().ok()?;
        return Some((format!("[{host}]"), port));
    }
    let (host, port_text) = local.rsplit_once(':')?;
    if host.is_empty() {
        return None;
    }
    let port = port_text.parse::<u16>().ok()?;
    Some((host.to_owned(), port))
}

#[cfg(any(test, target_os = "macos", target_os = "linux"))]
fn endpoint_is_listener(proto: &str, name: &str) -> bool {
    if name.contains("->") {
        return false;
    }
    if proto.eq_ignore_ascii_case("TCP") {
        let upper = name.to_ascii_uppercase();
        if upper.contains('(') {
            return upper.contains("LISTEN");
        }
    }
    true
}

fn canonical_proto(proto: &str) -> String {
    let upper = proto.to_ascii_uppercase();
    if upper.starts_with("TCP") {
        "TCP".to_owned()
    } else if upper.starts_with("UDP") {
        "UDP".to_owned()
    } else {
        upper
    }
}

#[cfg(any(test, target_os = "windows"))]
fn is_listening_state(token: &str) -> bool {
    let upper = token.to_ascii_uppercase();
    upper == "LISTENING" || upper == "LISTEN" || token == "侦听" || token == "正在侦听"
}

#[cfg(any(test, target_os = "macos", target_os = "linux"))]
fn decode_lsof_command(raw: &str) -> String {
    let mut decoded = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("\\x") {
        decoded.push_str(&rest[..start]);
        let hex = rest.get(start + 2..start + 4).unwrap_or("");
        if hex.len() == 2
            && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            decoded.push(char::from(byte));
            rest = &rest[start + 4..];
            continue;
        }
        decoded.push('\\');
        rest = &rest[start + 1..];
    }
    decoded.push_str(rest);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        "unknown".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn is_unknown(process: &str) -> bool {
    let trimmed = process.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown")
}

pub(crate) fn items_from_ports(rows: &[PortRow], query: &str, limit: usize) -> Vec<SearchItem> {
    let filter = normalize_filter(query);
    let exact = exact_port(&filter);
    let mut matched: Vec<&PortRow> = rows
        .iter()
        .filter(|row| row_matches(row, &filter))
        .collect();
    matched.sort_by(|left, right| cmp_rows(left, right, exact));
    let limit = util::effective_limit(limit);
    let shown = matched.len().min(limit);
    matched
        .into_iter()
        .take(limit)
        .enumerate()
        .map(|(index, row)| port_item(row, (shown - index) as i64))
        .collect()
}

fn query_filter(ctx: &QueryContext) -> String {
    let text = util::search_text(ctx);
    if util::normalized_trigger(ctx).is_none() && PortKillerPlugin::matches_global_query(text) {
        let normalized = normalize_ws(text).to_ascii_lowercase();
        return keyword_tail(&normalized).unwrap_or("").to_owned();
    }
    normalize_filter(text)
}

fn normalize_filter(query: &str) -> String {
    let text = normalize_ws(query);
    if text.is_empty() {
        return String::new();
    }
    let lower = text.to_ascii_lowercase();
    if let Some(rest) = keyword_tail(&lower) {
        return rest.to_owned();
    }
    text
}

fn row_matches(row: &PortRow, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    let filter_l = filter.to_ascii_lowercase();
    if row.process.to_ascii_lowercase().contains(&filter_l)
        || row.user.to_ascii_lowercase().contains(&filter_l)
        || row.bind.to_ascii_lowercase().contains(&filter_l)
        || row.proto.to_ascii_lowercase().contains(&filter_l)
    {
        return true;
    }
    if filter.chars().all(|ch| ch.is_ascii_digit()) {
        return row.port.to_string().contains(filter) || row.pid.to_string() == filter;
    }
    false
}

fn exact_port(filter: &str) -> Option<u16> {
    if filter.is_empty() || !filter.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    filter.parse::<u16>().ok()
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

fn port_item(row: &PortRow, score: i64) -> SearchItem {
    let port = row.port.to_string();
    let pid = row.pid.to_string();
    let url = format!("http://127.0.0.1:{port}");
    util::draft_item(ItemDraft {
        id: item_id(row),
        title: format!(":{port} · {}", row.process),
        subtitle: format!(
            "PID {pid} · {} · {} · {}",
            row.bind,
            row.proto,
            display_user(&row.user)
        ),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(preview_text(row, &url)),
        badge: Some(format!(":{port}")),
        score,
        primary: execute_action("term", &pid),
        secondary: vec![
            util::named(
                "force-kill",
                "Force Kill (SIGKILL)",
                "⌘⌫",
                execute_action("kill", &pid),
            ),
            util::named(
                "open-url",
                &format!("Open {url}"),
                "⌘O",
                ItemAction::OpenUrl { url },
            ),
            util::named(
                "copy-port",
                "Copy Port",
                "⌘C",
                ItemAction::CopyText { text: port },
            ),
            util::named(
                "copy-pid",
                "Copy PID",
                "⇧⌘C",
                ItemAction::CopyText { text: pid },
            ),
        ],
    })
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

fn execute_action(action_id: &str, pid: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: action_id.to_owned(),
        payload: pid.to_owned(),
    }
}

fn display_user(user: &str) -> &str {
    let trimmed = user.trim();
    if trimmed.is_empty() { "-" } else { trimmed }
}

fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\n', '\r'], " ")
}

fn guide_item(title: &str, detail: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "port-killer:error".to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(detail.trim(), 160),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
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

fn parse_pid(payload: &str) -> anyhow::Result<u32> {
    payload
        .trim()
        .parse::<u32>()
        .map_err(|_| anyhow::anyhow!("invalid pid"))
}

fn pid_is_protected(pid: u32) -> bool {
    pid <= 1 || pid == std::process::id()
}

fn termination_toast(force: bool, pid: u32) -> String {
    let signal = if force { "SIGKILL" } else { "SIGTERM" };
    format!("Freed port via {signal} (PID {pid})")
}

fn normalize_ws(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn keyword_tail(normalized: &str) -> Option<&str> {
    for keyword in GLOBAL_KEYWORDS {
        if normalized == *keyword {
            return Some("");
        }
        let Some(rest) = normalized.strip_prefix(keyword) else {
            continue;
        };
        if let Some(stripped) = rest.strip_prefix(' ') {
            return Some(stripped.trim());
        }
        let keyword_is_ascii = keyword.bytes().all(|byte| byte.is_ascii());
        if !keyword_is_ascii && !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()) {
            return Some(rest);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(port: u16, pid: u32, proto: &str, process: &str, bind: &str, user: &str) -> PortRow {
        PortRow {
            port,
            pid,
            proto: proto.to_owned(),
            process: process.to_owned(),
            user: user.to_owned(),
            bind: bind.to_owned(),
        }
    }

    #[test]
    fn metadata_describes_port_killer() {
        assert_eq!(META.id, "port-killer");
        assert_eq!(META.name, "Port Killer");
        assert_eq!(
            META.description,
            "Inspect listening network ports and terminate processes"
        );
        assert_eq!(META.trigger, "port");
        assert_eq!(META.icon_key, "network");
        assert_eq!(META.accent_hex, "#EF4444");
        assert_eq!(META.category, "Developer");
        assert_eq!(
            META.placeholder,
            "Filter by port number (e.g. 3000) or process name"
        );
        assert_eq!(META.debounce_ms, 80);
    }

    #[test]
    fn parses_macos_lsof_and_dedups_dual_stack() {
        let sample = "\
COMMAND     PID USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
node       1234 dev   20u  IPv4 0x1      0t0  TCP 127.0.0.1:3000 (LISTEN)
node       1234 dev   21u  IPv6 0x2      0t0  TCP *:3000 (LISTEN)
node       1234 dev   23u  IPv6 0x3      0t0  TCP [::]:3000 (LISTEN)
python     2222 dev    5u  IPv4 0x4      0t0  TCP 127.0.0.1:8080 (LISTEN)
postgres    333 dev    7u  IPv6 0x5      0t0  TCP [::1]:5432 (LISTEN)
Brave\\x20   863 dev   44u  IPv4 0x6      0t0  UDP *:5353
Brave\\x20   863 dev   45u  IPv6 0x7      0t0  UDP *:5353
identitys   739 dev    7u  IPv4 0x8      0t0  UDP *:*
ssh         50 dev    3u  IPv4 0x9      0t0  TCP 10.0.0.1:22->10.0.0.2:50000 (ESTABLISHED)
";
        let rows = parse_lsof_output(sample);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], row(3000, 1234, "TCP", "node", "*", "dev"));
        assert_eq!(rows[1], row(5353, 863, "UDP", "Brave", "*", "dev"));
        assert_eq!(rows[2], row(5432, 333, "TCP", "postgres", "[::1]", "dev"));
        assert_eq!(
            rows[3],
            row(8080, 2222, "TCP", "python", "127.0.0.1", "dev")
        );
        assert!(rows.iter().all(|item| item.port != 22));
    }

    #[test]
    fn parses_linux_ss_listeners() {
        let sample = "\
LISTEN 0 128 0.0.0.0:22 0.0.0.0:* users:((\"sshd\",pid=800,fd=3))
LISTEN 0 511 127.0.0.1:5173 0.0.0.0:* users:((\"vite\",pid=9123,fd=19))
LISTEN 0 511 [::1]:5173 [::]:* users:((\"vite\",pid=9123,fd=19))
";
        let rows = parse_ss_output(sample);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], row(22, 800, "TCP", "sshd", "0.0.0.0", ""));
        assert_eq!(rows[1].port, 5173);
        assert_eq!(rows[1].pid, 9123);
        assert_eq!(rows[1].process, "vite");
        assert_eq!(rows[1].proto, "TCP");
        assert_eq!(rows[1].bind, "127.0.0.1");
    }

    #[test]
    fn parses_windows_netstat_and_tasklist_names() {
        let netstat = "\
Active Connections

  Proto  Local Address          Foreign Address        State           PID
  TCP    0.0.0.0:3000           0.0.0.0:0              LISTENING       4412
  TCP    127.0.0.1:3000         0.0.0.0:0              LISTENING       4412
  TCP    10.0.0.8:51234         1.2.3.4:443            ESTABLISHED     4412
  TCP    [::1]:8080             [::]:0                 LISTENING       5500
";
        let tasklist = "\
\"node.exe\",\"4412\",\"Console\",\"1\",\"12,345 K\"
\"Code.exe\",\"5500\",\"Console\",\"1\",\"80,000 K\"
";
        let rows = parse_netstat_output(netstat, tasklist);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], row(3000, 4412, "TCP", "node", "0.0.0.0", ""));
        assert_eq!(rows[1], row(8080, 5500, "TCP", "Code", "[::1]", ""));
    }

    #[test]
    fn filters_by_port_process_and_pid_and_prefers_exact_port() {
        let rows = vec![
            row(8080, 50, "TCP", "node", "127.0.0.1", "dev"),
            row(3000, 77, "TCP", "python", "*", "dev"),
            row(3001, 1234, "TCP", "vite", "*", "dev"),
            row(13000, 9, "TCP", "other", "*", "dev"),
            row(4000, 12345, "UDP", "node", "*", "dev"),
        ];
        let by_port = items_from_ports(&rows, "port 3000", 20);
        assert_eq!(by_port.len(), 2);
        assert_eq!(by_port[0].title, ":3000 · python");
        assert_eq!(by_port[1].title, ":13000 · other");
        assert!(by_port[0].score > by_port[1].score);

        let by_name = items_from_ports(&rows, "node", 20);
        assert_eq!(by_name.len(), 2);
        assert_eq!(by_name[0].title, ":4000 · node");
        assert_eq!(by_name[1].title, ":8080 · node");

        let by_pid = items_from_ports(&rows, "1234", 20);
        assert_eq!(by_pid.len(), 1);
        assert_eq!(by_pid[0].title, ":3001 · vite");

        let node = &by_port[0];
        assert_eq!(node.subtitle, "PID 77 · * · TCP · dev");
        assert_eq!(node.badge.as_deref(), Some(":3000"));
        let preview = node.preview_text.as_deref().unwrap();
        for needle in [
            "Port",
            "3000",
            "Bind Address",
            "Protocol",
            "TCP",
            "Process",
            "python",
            "PID",
            "77",
            "User",
            "dev",
            "http://127.0.0.1:3000",
        ] {
            assert!(preview.contains(needle), "{preview}");
        }
        assert!(matches!(
            &node.primary_action,
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } if plugin_id == "port-killer" && action_id == "term" && payload == "77"
        ));
        assert_eq!(node.secondary_actions.len(), 4);
        assert_eq!(node.secondary_actions[0].label, "Force Kill (SIGKILL)");
        assert!(matches!(
            &node.secondary_actions[0].action,
            ItemAction::ExecutePlugin { action_id, payload, .. }
                if action_id == "kill" && payload == "77"
        ));
        assert_eq!(
            node.secondary_actions[1].label,
            "Open http://127.0.0.1:3000"
        );
        assert!(matches!(
            &node.secondary_actions[1].action,
            ItemAction::OpenUrl { url } if url == "http://127.0.0.1:3000"
        ));
        assert_eq!(node.secondary_actions[2].label, "Copy Port");
        assert!(matches!(
            &node.secondary_actions[2].action,
            ItemAction::CopyText { text } if text == "3000"
        ));
        assert_eq!(node.secondary_actions[3].label, "Copy PID");
        assert!(matches!(
            &node.secondary_actions[3].action,
            ItemAction::CopyText { text } if text == "77"
        ));
    }

    #[test]
    fn global_query_matches_port_phrases_only() {
        for query in [
            "端口",
            "端口占用",
            "杀端口",
            "kill port",
            "Kill Port",
            "port 3000",
            "PORT 8080",
            "  port   80  ",
            "端口3000",
        ] {
            assert!(matches_global_query(query), "{query}");
            assert!(PortKillerPlugin::matches_global_query(query), "{query}");
        }
        for query in [
            "",
            "   ",
            "report",
            "portfolio",
            "important",
            "airport",
            "kill",
            "3000",
            "process",
            "open safari",
            "port 3000 extra",
            "support",
        ] {
            assert!(!matches_global_query(query), "{query}");
        }
    }

    #[test]
    fn discovery_commands_do_not_use_a_shell() {
        let term = signal_command(1234, false);
        let kill = signal_command(1234, true);
        for command in [&term, &kill] {
            assert!(!matches!(
                command.program.as_str(),
                "sh" | "bash" | "zsh" | "cmd" | "powershell" | "pwsh"
            ));
        }
        if cfg!(windows) {
            assert_eq!(term.program, "taskkill");
            assert_eq!(term.args, ["/PID", "1234"]);
            assert_eq!(kill.args, ["/F", "/PID", "1234"]);
        } else {
            assert_eq!(term.program, "kill");
            assert_eq!(term.args, ["-TERM", "1234"]);
            assert_eq!(kill.args, ["-KILL", "1234"]);
        }
        let lsof = lsof_command();
        assert_eq!(lsof.program, "lsof");
        assert_eq!(lsof.args, ["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP"]);
        let ss = ss_command();
        assert_eq!(ss.program, "ss");
        assert_eq!(ss.args, ["-tlnpH"]);
        let fallback = lsof_fallback_command();
        assert_eq!(fallback.program, "lsof");
        assert_eq!(fallback.args, ["-nP", "-iTCP", "-sTCP:LISTEN"]);
        let netstat = netstat_command();
        assert_eq!(netstat.program, "netstat");
        assert_eq!(netstat.args, ["-ano", "-p", "TCP"]);
        let tasklist = tasklist_command();
        assert_eq!(tasklist.program, "tasklist");
        assert_eq!(tasklist.args, ["/FO", "CSV", "/NH"]);
        assert_eq!(
            termination_toast(false, 1234),
            "Freed port via SIGTERM (PID 1234)"
        );
        assert_eq!(
            termination_toast(true, 1234),
            "Freed port via SIGKILL (PID 1234)"
        );
    }

    #[tokio::test]
    async fn execute_refuses_protected_invalid_and_unknown_actions() {
        let plugin = PortKillerPlugin::new();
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
                .run_execute("kill", invalid, &cancel)
                .await
                .expect_err("invalid pid must be refused");
            assert!(err.to_string().contains("invalid pid"), "{err:#}");
        }
        let err = plugin
            .run_execute("pause", "1234", &cancel)
            .await
            .expect_err("unknown action must fail");
        assert!(
            err.to_string().contains("unsupported port action"),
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
            raw_query: "port".to_owned(),
            trigger: Some("port".to_owned()),
            terms: String::new(),
            limit: 20,
        };
        assert!(plugin.run_query(&ctx, &canceled).await.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_sends_signals_without_closing_launcher() {
        let plugin = PortKillerPlugin::new();
        let cancel = CancellationToken::new();
        for (action, force) in [("term", false), ("kill", true)] {
            let mut child = std::process::Command::new("/bin/sleep")
                .arg("30")
                .spawn()
                .expect("spawn sleep");
            let pid = child.id();
            let outcome = plugin
                .run_execute(action, &pid.to_string(), &cancel)
                .await
                .expect("signal");
            assert!(!outcome.close_launcher);
            assert_eq!(
                outcome.toast.as_deref(),
                Some(termination_toast(force, pid).as_str())
            );
            let status = child.wait().expect("wait");
            assert!(!status.success());
        }
    }
}
