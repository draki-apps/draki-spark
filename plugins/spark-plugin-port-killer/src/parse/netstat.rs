use std::collections::BTreeMap;

use crate::model::{PortRow, canonical_proto, finish, split_host_port};

pub(crate) fn parse_netstat_output(netstat: &str, tasklist: &str) -> Vec<PortRow> {
    let mut rows: Vec<PortRow> = netstat.lines().filter_map(parse_netstat_line).collect();
    if !tasklist.trim().is_empty() {
        apply_process_names(&mut rows, &parse_tasklist_names(tasklist));
    }
    finish(rows)
}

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

fn parse_tasklist_names(text: &str) -> BTreeMap<u32, String> {
    let mut names = BTreeMap::new();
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

fn apply_process_names(rows: &mut [PortRow], names: &BTreeMap<u32, String>) {
    for row in rows {
        if let Some(process) = names.get(&row.pid) {
            row.process = process.clone();
        }
    }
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

fn is_listening_state(token: &str) -> bool {
    let upper = token.to_ascii_uppercase();
    upper == "LISTENING" || upper == "LISTEN" || token == "侦听" || token == "正在侦听"
}
