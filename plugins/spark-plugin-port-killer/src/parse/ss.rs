use crate::model::{PortRow, finish, split_host_port};

pub(crate) fn parse_ss_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().flat_map(parse_ss_line))
}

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
