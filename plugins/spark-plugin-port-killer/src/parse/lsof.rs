use crate::model::{PortRow, canonical_proto, finish, split_host_port};

pub(crate) fn parse_lsof_output(text: &str) -> Vec<PortRow> {
    finish(text.lines().filter_map(parse_lsof_line))
}

fn parse_lsof_line(line: &str) -> Option<PortRow> {
    let line = line.trim_start_matches('\u{feff}').trim();
    if line.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = line.split_whitespace().collect();
    if tokens.len() < 6 {
        return None;
    }
    let pid = tokens[1].parse::<u32>().ok()?;
    let user = tokens[2].to_owned();
    // Skip COMMAND(0), PID(1), USER(2), FD(3), TYPE(4); search from right before endpoint
    // so usernames like "tcp" never collide with the NODE protocol column.
    let proto_idx = (4..tokens.len().saturating_sub(1)).rev().find(|&idx| {
        tokens[idx].eq_ignore_ascii_case("TCP") || tokens[idx].eq_ignore_ascii_case("UDP")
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
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() {
            match bytes[index + 1] {
                b'x' if index + 3 < bytes.len() => {
                    if let Ok(hex_str) = std::str::from_utf8(&bytes[index + 2..index + 4])
                        && hex_str.bytes().all(|b| b.is_ascii_hexdigit())
                        && let Ok(decoded) = u8::from_str_radix(hex_str, 16)
                    {
                        out.push(decoded);
                        index += 4;
                        continue;
                    }
                }
                b't' => {
                    out.push(b' ');
                    index += 2;
                    continue;
                }
                b'n' | b'r' => {
                    out.push(b' ');
                    index += 2;
                    continue;
                }
                b'\\' => {
                    out.push(b'\\');
                    index += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    let decoded = String::from_utf8_lossy(&out);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        "unknown".to_owned()
    } else {
        trimmed.to_owned()
    }
}
