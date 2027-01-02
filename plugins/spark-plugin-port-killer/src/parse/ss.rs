use crate::model::{PortRow, canonical_proto, finish, split_host_port};

pub(crate) fn parse_ss_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().flat_map(parse_ss_line))
}

fn parse_ss_line(line: &str) -> Vec<PortRow> {
    let line = line.trim_start_matches('\u{feff}').trim();
    if line.is_empty() || line.starts_with("State") || line.starts_with("Netid") {
        return Vec::new();
    }
    let head = line.split("users:").next().unwrap_or(line);
    let tokens: Vec<&str> = head.split_whitespace().collect();
    let Some((proto, local_token)) = extract_proto_and_local(&tokens) else {
        return Vec::new();
    };
    let Some((bind, port)) = split_host_port(local_token) else {
        return Vec::new();
    };
    let users = parse_ss_users(line);
    if users.is_empty() {
        return vec![PortRow {
            port,
            pid: 0,
            proto,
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
            proto: proto.clone(),
            process,
            user: String::new(),
            bind: bind.clone(),
        })
        .collect()
}

fn extract_proto_and_local<'a>(tokens: &[&'a str]) -> Option<(String, &'a str)> {
    if tokens.len() < 4 {
        return None;
    }
    let first = tokens[0];
    if first.eq_ignore_ascii_case("LISTEN") {
        return Some(("TCP".to_owned(), tokens[3]));
    }
    let upper = first.to_ascii_uppercase();
    if (upper.starts_with("TCP") || upper.starts_with("UDP")) && tokens.len() >= 5 {
        let proto = canonical_proto(first);
        let state = tokens[1].to_ascii_uppercase();
        let valid_state = if proto == "TCP" {
            state == "LISTEN"
        } else {
            state == "UNCONN" || state == "LISTEN"
        };
        if valid_state {
            return Some((proto, tokens[4]));
        }
    }
    None
}

fn parse_ss_users(text: &str) -> Vec<(String, u32)> {
    let Some(users_idx) = text.find("users:") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut rest = &text[users_idx + 6..];
    while let Some(start) = rest.find("pid=") {
        let name = process_name_before_pid(&rest[..start]).unwrap_or_else(|| "unknown".to_owned());
        let after = &rest[start + 4..];
        let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if let Ok(pid) = digits.parse::<u32>() {
            found.push((name, pid));
        }
        let advance = 4 + digits.len().max(1);
        rest = &rest[start + advance..];
    }
    found
}

fn process_name_before_pid(before: &str) -> Option<String> {
    let trimmed = before.trim_end().strip_suffix(',')?.trim_end();
    let trimmed = trimmed.strip_suffix('"')?;
    let start = if let Some(tuple_open) = trimmed.rfind("(\"") {
        tuple_open + 2
    } else {
        trimmed.rfind('"')? + 1
    };
    let name = trimmed[start..].replace("\\\"", "\"");
    let clean = name.trim();
    if clean.is_empty() {
        None
    } else {
        Some(clean.to_owned())
    }
}
