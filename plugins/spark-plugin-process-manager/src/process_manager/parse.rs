//! `ps` and Windows `tasklist` parsers, plus macOS memory and load helpers.

use super::model::{ProcessRow, VmStat};

pub(crate) fn parse_process_listing(text: &str, windows: bool) -> Vec<ProcessRow> {
    if windows {
        parse_tasklist_csv(text)
    } else {
        parse_ps_output(text)
    }
}

pub(crate) fn parse_ps_output(text: &str) -> Vec<ProcessRow> {
    text.lines().filter_map(parse_ps_line).collect()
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

pub(crate) fn parse_tasklist_csv(text: &str) -> Vec<ProcessRow> {
    text.lines().filter_map(parse_tasklist_line).collect()
}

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
    let user = fields
        .get(6)
        .map(|u| u.trim())
        .filter(|u| !u.eq_ignore_ascii_case("N/A"))
        .unwrap_or("")
        .to_owned();
    Some(ProcessRow {
        pid,
        ppid: 0,
        user,
        cpu: 0.0,
        pmem: 0.0,
        rss_kb: parse_tasklist_memory(&fields[4]),
        etime: String::new(),
        state: "R".to_owned(),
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

pub(crate) fn parse_proc_meminfo(text: &str) -> Option<u64> {
    let mut total_kb = None;
    let mut avail_kb = None;
    let mut free_kb = 0_u64;
    let mut buffers_kb = 0_u64;
    let mut cached_kb = 0_u64;
    let mut sreclaim_kb = 0_u64;
    let mut shmem_kb = 0_u64;

    for line in text.lines() {
        let Some((label, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(value) = rest
            .split_whitespace()
            .next()
            .and_then(|num| num.parse::<u64>().ok())
        else {
            continue;
        };
        match label.trim() {
            "MemTotal" => total_kb = Some(value),
            "MemAvailable" => avail_kb = Some(value),
            "MemFree" => free_kb = value,
            "Buffers" => buffers_kb = value,
            "Cached" => cached_kb = value,
            "SReclaimable" => sreclaim_kb = value,
            "Shmem" => shmem_kb = value,
            _ => {}
        }
    }

    let total = total_kb?;
    let available = avail_kb.unwrap_or_else(|| {
        free_kb
            .saturating_add(buffers_kb)
            .saturating_add(cached_kb)
            .saturating_add(sreclaim_kb)
            .saturating_sub(shmem_kb)
    });
    Some(total.saturating_sub(available).saturating_mul(1024))
}

pub(crate) fn parse_proc_loadavg(text: &str) -> Option<[f64; 3]> {
    let mut tokens = text.split_whitespace();
    let one = tokens.next()?.parse::<f64>().ok()?;
    let five = tokens.next()?.parse::<f64>().ok()?;
    let fifteen = tokens.next()?.parse::<f64>().ok()?;
    Some([one, five, fifteen])
}

pub(crate) fn parse_uptime_loadavg(text: &str) -> Option<[f64; 3]> {
    let lower = text.to_ascii_lowercase();
    let idx = lower
        .find("load average:")
        .or_else(|| lower.find("load averages:"))?;
    let tail = text[idx..].split_once(':')?.1;
    parse_loadavg(tail)
}

pub(crate) fn parse_windows_host_stats(text: &str) -> (Option<u64>, Option<f64>) {
    let mut total_kb: Option<u64> = None;
    let mut free_kb: Option<u64> = None;
    let mut cpu_samples: Vec<f64> = Vec::new();

    for line in text.lines() {
        let trimmed = line.trim();
        let Some((key, raw_val)) = trimmed.split_once('=').or_else(|| trimmed.split_once(':'))
        else {
            continue;
        };
        let key = key.trim().trim_matches('"').to_ascii_lowercase();
        let val = raw_val
            .trim()
            .trim_end_matches(',')
            .trim_matches('"')
            .trim();
        match key.as_str() {
            "totalvisiblememorysize" => total_kb = val.parse::<u64>().ok(),
            "freephysicalmemory" => free_kb = val.parse::<u64>().ok(),
            "loadpercentage" => {
                if let Ok(pct) = val.parse::<f64>() {
                    cpu_samples.push(pct.clamp(0.0, 100.0));
                }
            }
            _ => {}
        }
    }

    let used_bytes = match (total_kb, free_kb) {
        (Some(total), Some(free)) if total > 0 => {
            Some(total.saturating_sub(free).saturating_mul(1024))
        }
        _ => None,
    };
    let cpu_pct = if cpu_samples.is_empty() {
        None
    } else {
        Some(cpu_samples.iter().sum::<f64>() / cpu_samples.len() as f64)
    };
    (used_bytes, cpu_pct)
}
