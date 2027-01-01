use crate::model::{PortRow, canonical_proto, finish, split_host_port};

pub(crate) fn parse_lsof_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().filter_map(parse_lsof_line))
}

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
