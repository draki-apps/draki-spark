pub(crate) const GLOBAL_KEYWORDS: &[&str] = &[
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

pub(crate) fn finish(rows: impl IntoIterator<Item = PortRow>) -> Vec<PortRow> {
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
    let without_zone = inner.split('%').next().unwrap_or(inner);
    match without_zone {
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

pub(crate) fn split_host_port(endpoint: &str) -> Option<(String, u16)> {
    let endpoint = endpoint.trim();
    let local = endpoint.split("->").next()?.trim();
    if local.starts_with('[') {
        let close = local.find(']')?;
        let host = &local[1..close];
        if host.is_empty() {
            return None;
        }
        let after = &local[close + 1..];
        let (zone, port_text) = after.rsplit_once(':')?;
        if !zone.is_empty() && !zone.starts_with('%') {
            return None;
        }
        let port = port_text.parse::<u16>().ok()?;
        if port == 0 {
            return None;
        }
        let formatted = if zone.is_empty() {
            format!("[{host}]")
        } else {
            format!("[{host}{zone}]")
        };
        return Some((formatted, port));
    }
    let (host, port_text) = local.rsplit_once(':')?;
    if host.is_empty() {
        return None;
    }
    let port = port_text.parse::<u16>().ok()?;
    if port == 0 {
        return None;
    }
    Some((host.to_owned(), port))
}

pub(crate) fn canonical_proto(proto: &str) -> String {
    let upper = proto.to_ascii_uppercase();
    if upper.starts_with("TCP") {
        "TCP".to_owned()
    } else if upper.starts_with("UDP") {
        "UDP".to_owned()
    } else {
        upper
    }
}

pub(crate) fn is_unknown(process: &str) -> bool {
    let trimmed = process.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown")
}

pub(crate) fn normalize_ws(query: &str) -> String {
    query.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn keyword_tail(normalized: &str) -> Option<&str> {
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

pub(crate) fn matches_global_query(query: &str) -> bool {
    let normalized = normalize_ws(query).to_ascii_lowercase();
    match keyword_tail(&normalized) {
        Some(rest) => rest.is_empty() || rest.chars().all(|ch| ch.is_ascii_digit()),
        None => false,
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
