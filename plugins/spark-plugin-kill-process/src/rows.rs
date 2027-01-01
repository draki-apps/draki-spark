//! `ps` / `tasklist` rows, ranked by CPU then RSS then pid.

use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRow {
    pub pid: u32,
    pub cpu: String,
    pub rss_kb: u64,
    pub command: String,
}

#[cfg(test)]
pub fn parse_ps_output(text: &str) -> Vec<ProcessRow> {
    parse_listing(text, false)
}

#[cfg(test)]
pub fn parse_tasklist_output(text: &str) -> Vec<ProcessRow> {
    parse_listing(text, true)
}

pub fn parse_listing(text: &str, windows: bool) -> Vec<ProcessRow> {
    let mut rows: Vec<ProcessRow> = if windows {
        text.lines().filter_map(parse_tasklist_line).collect()
    } else {
        text.lines().filter_map(parse_ps_line).collect()
    };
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
    let cpu = parts.next()?.to_owned();
    let _pmem = parts.next()?;
    let rss_kb = parts.next()?.parse::<u64>().ok()?;
    let command = parts.collect::<Vec<_>>().join(" ");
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

fn cpu_value(cpu: &str) -> f64 {
    cpu.parse::<f64>().unwrap_or(0.0)
}

pub fn process_basename(command: &str) -> String {
    let Some(name) = Path::new(command).file_name() else {
        return command.to_owned();
    };
    let name = name.to_string_lossy();
    if name.is_empty() {
        command.to_owned()
    } else {
        name.into_owned()
    }
}

pub fn process_subtitle(row: &ProcessRow) -> String {
    let pid = row.pid;
    let mb = row.rss_kb / 1024;
    let cpu = &row.cpu;
    format!("PID {pid} · {mb} MB · {cpu}% CPU")
}

pub fn ps_args() -> Vec<String> {
    vec!["-axo".to_owned(), "pid=,pcpu=,pmem=,rss=,comm=".to_owned()]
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
