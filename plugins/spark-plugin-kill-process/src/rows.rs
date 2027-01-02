//! `ps` / `tasklist` rows, ranked by CPU then RSS then pid, with cross-OS basename & PID guards.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRow {
    pub pid: u32,
    pub cpu: String,
    pub rss_kb: u64,
    pub command: String,
}

pub fn parse_ps_output(text: &str) -> Vec<ProcessRow> {
    sort_rows(text.lines().filter_map(parse_ps_line).collect())
}

pub fn parse_tasklist_output(text: &str) -> Vec<ProcessRow> {
    sort_rows(text.lines().filter_map(parse_tasklist_line).collect())
}

pub fn parse_listing(text: &str, windows: bool) -> Vec<ProcessRow> {
    if windows {
        parse_tasklist_output(text)
    } else {
        parse_ps_output(text)
    }
}

fn sort_rows(mut rows: Vec<ProcessRow>) -> Vec<ProcessRow> {
    rows.sort_by(|left, right| {
        cpu_value(&right.cpu)
            .total_cmp(&cpu_value(&left.cpu))
            .then(right.rss_kb.cmp(&left.rss_kb))
            .then(left.pid.cmp(&right.pid))
    });
    rows
}

fn parse_ps_line(line: &str) -> Option<ProcessRow> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.split_whitespace();
    let pid = parts.next()?.parse::<u32>().ok()?;
    let cpu = sanitize_inline(parts.next()?);
    let _pmem = parts.next()?;
    let rss_kb = parts.next()?.parse::<u64>().ok()?;
    let raw_cmd = parts.collect::<Vec<_>>().join(" ");
    let command = sanitize_inline(&raw_cmd);
    if command.is_empty() {
        return None;
    }
    Some(ProcessRow {
        pid,
        cpu,
        rss_kb,
        command,
    })
}

fn parse_tasklist_line(line: &str) -> Option<ProcessRow> {
    let line = line.trim();
    if line.is_empty() {
        return None;
    }
    let fields = parse_csv_record(line)?;
    if fields.len() < 5 || fields[0].trim().eq_ignore_ascii_case("image name") {
        return None;
    }
    let command = sanitize_inline(&fields[0]);
    if command.is_empty() {
        return None;
    }
    let pid = fields[1].trim().parse::<u32>().ok()?;
    Some(ProcessRow {
        pid,
        cpu: "0".to_owned(),
        rss_kb: tasklist_memory(&fields[4]),
        command,
    })
}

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

fn tasklist_memory(text: &str) -> u64 {
    let mut number = String::new();
    let mut unit = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
        } else if ch.is_ascii_alphabetic() {
            unit.push(ch.to_ascii_uppercase());
        }
    }
    let Ok(value) = number.parse::<u64>() else {
        return 0;
    };
    match unit.as_str() {
        "B" => value / 1024,
        "M" | "MB" => value.saturating_mul(1024),
        "G" | "GB" => value.saturating_mul(1024 * 1024),
        _ => value,
    }
}

pub(crate) fn cpu_value(cpu: &str) -> f64 {
    cpu.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(0.0)
}

pub fn sanitize_inline(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                ch
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn process_basename(command: &str) -> String {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some((_, after_bundle)) = trimmed.rsplit_once(".app/Contents/MacOS/") {
        let without_flags = after_bundle
            .split_once(" -")
            .map_or(after_bundle, |(exe, _)| exe)
            .trim();
        let leaf = last_path_segment(without_flags);
        if !leaf.is_empty() {
            return leaf.to_owned();
        }
    }
    if let Some(rest) = trimmed.strip_prefix('"')
        && let Some((quoted_exe, _)) = rest.split_once('"')
    {
        let leaf = last_path_segment(quoted_exe);
        if !leaf.is_empty() {
            return leaf.to_owned();
        }
    }
    if let Some(exe_pos) = trimmed
        .as_bytes()
        .windows(4)
        .position(|w| w.eq_ignore_ascii_case(b".exe"))
    {
        let end = exe_pos + 4;
        let next_ok = trimmed
            .get(end..)
            .and_then(|tail| tail.chars().next())
            .is_none_or(char::is_whitespace);
        if next_ok && let Some(exe_prefix) = trimmed.get(..end) {
            let leaf = last_path_segment(exe_prefix);
            if !leaf.is_empty() {
                return leaf.to_owned();
            }
        }
    }
    let first_token = trimmed.split_whitespace().next().unwrap_or(trimmed);
    if first_token.contains(['/', '\\']) {
        let leaf = last_path_segment(first_token);
        if !leaf.is_empty() {
            return leaf.to_owned();
        }
    }
    let rest = trimmed.strip_prefix(first_token).unwrap_or("").trim_start();
    if rest.contains(['/', '\\', '-', '=']) {
        return first_token.to_owned();
    }
    trimmed.to_owned()
}

fn last_path_segment(path: &str) -> &str {
    let stripped = path.trim().trim_end_matches(['/', '\\']);
    stripped
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(stripped)
        .trim()
}

pub fn format_memory_kb(rss_kb: u64) -> String {
    if rss_kb >= 1024 * 1024 {
        let gb = rss_kb as f64 / (1024.0 * 1024.0);
        format!("{gb:.1} GB")
    } else if rss_kb >= 1024 {
        format!("{} MB", rss_kb / 1024)
    } else {
        format!("{rss_kb} KB")
    }
}

pub fn process_badge(row: &ProcessRow, windows: bool) -> String {
    let mem = format_memory_kb(row.rss_kb);
    if windows && cpu_value(&row.cpu) == 0.0 {
        mem
    } else {
        format!("{mem} · {}% CPU", row.cpu)
    }
}

pub fn process_subtitle(row: &ProcessRow) -> String {
    let pid = row.pid;
    let mem = format_memory_kb(row.rss_kb);
    let cpu = &row.cpu;
    format!("PID {pid} · {mem} · {cpu}% CPU")
}

pub fn ps_args() -> Vec<String> {
    vec![
        "-axo".to_owned(),
        "pid=,pcpu=,pmem=,rss=,command=".to_owned(),
    ]
}

pub fn signal_args(os: &str, pid: u32, force: bool) -> (&'static str, Vec<String>) {
    let pid_text = pid.to_string();
    if os.trim().eq_ignore_ascii_case("windows") {
        let args = if force {
            vec!["/F".to_owned(), "/PID".to_owned(), pid_text]
        } else {
            vec!["/PID".to_owned(), pid_text]
        };
        ("taskkill", args)
    } else {
        let signal = if force { "-KILL" } else { "-TERM" };
        ("kill", vec![signal.to_owned(), pid_text])
    }
}

pub fn parse_pid(payload: &str) -> Result<u32, String> {
    let trimmed = payload.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid pid".to_owned());
    }
    trimmed.parse::<u32>().map_err(|_| "invalid pid".to_owned())
}

pub fn pid_is_protected(pid: u32) -> bool {
    pid <= 1 || self_pid().is_some_and(|current| current == pid)
}

pub fn pid_is_protected_for_os(os: &str, pid: u32) -> bool {
    pid_is_protected(pid) || (os.trim().eq_ignore_ascii_case("windows") && pid == 4)
}

fn self_pid() -> Option<u32> {
    #[cfg(any(target_os = "wasi", target_arch = "wasm32"))]
    {
        None
    }
    #[cfg(not(any(target_os = "wasi", target_arch = "wasm32")))]
    {
        Some(std::process::id())
    }
}
