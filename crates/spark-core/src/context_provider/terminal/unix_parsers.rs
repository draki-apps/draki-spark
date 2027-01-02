#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;

use super::{Descendant, MAX_DESCENDANTS, MAX_PROCESS_DEPTH, is_interactive_shell};

#[cfg_attr(all(target_os = "windows", not(test)), allow(dead_code))]
pub(super) fn sanitize_tty_spec(output: &str) -> Option<&str> {
    let line = output.lines().next()?.trim();
    let spec = line.strip_prefix("/dev/").unwrap_or(line);
    let valid_prefix = spec.starts_with("tty") || spec.starts_with("pts/");
    if !valid_prefix
        || spec.len() > 32
        || !spec.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'/')
    {
        return None;
    }
    Some(spec)
}

#[cfg_attr(all(target_os = "windows", not(test)), allow(dead_code))]
pub(super) fn collect_ps_descendants(output: &str, root_pid: i32) -> Vec<Descendant> {
    if root_pid <= 0 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let Some((pid_tok, rest)) = split_ws_once(trimmed) else {
            continue;
        };
        let Some((ppid_tok, rest)) = split_ws_once(rest) else {
            continue;
        };
        let Some((stat_tok, comm_raw)) = split_ws_once(rest) else {
            continue;
        };
        let (Ok(pid), Ok(ppid)) = (pid_tok.parse::<i32>(), ppid_tok.parse::<i32>()) else {
            continue;
        };
        let comm = comm_raw.trim();
        if pid > 0 && pid != ppid && !comm.is_empty() {
            rows.push((pid, ppid, stat_tok.contains('+'), comm));
        }
    }
    let mut descendants = Vec::new();
    let mut frontier = vec![root_pid];
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS {
                return descendants;
            }
            for &(pid, ppid, foreground, comm) in &rows {
                if ppid != parent {
                    continue;
                }
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant {
                    pid,
                    depth,
                    name: comm.to_owned(),
                    foreground,
                });
                next.push(pid);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    descendants
}

fn split_ws_once(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => Some((&trimmed[..idx], trimmed[idx..].trim_start())),
        None => None,
    }
}

/// Parses `lsof -Fn` cwd output (`p<pid>`, `fcwd`, `n<path>`).
#[cfg(any(target_os = "macos", test))]
pub(super) fn parse_lsof_cwd(output: &str) -> Option<PathBuf> {
    let mut fd_is_cwd = false;
    let mut cwd = None;
    for raw_line in output.split(['\n', '\r']) {
        let Some(kind) = raw_line.chars().next() else {
            continue;
        };
        let rest = &raw_line[kind.len_utf8()..];
        match kind {
            'p' => fd_is_cwd = false,
            'f' => fd_is_cwd = rest == "cwd",
            'n' if fd_is_cwd
                && rest.starts_with('/')
                && !super::super::paths::str_has_control_chars(rest) =>
            {
                cwd = Some(PathBuf::from(rest));
            }
            _ => {}
        }
    }
    cwd
}

#[cfg_attr(all(target_os = "windows", not(test)), allow(dead_code))]
pub(super) fn parse_pgrep_children(output: &str) -> Vec<(i32, String)> {
    let mut children = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let Some((pid_text, name)) = split_ws_once(line) else {
            continue;
        };
        let Ok(pid) = pid_text.parse::<i32>() else {
            continue;
        };
        let name = name.trim();
        if pid > 0 && !name.is_empty() {
            children.push((pid, name.to_string()));
        }
    }
    children
}

#[cfg_attr(all(target_os = "windows", not(test)), allow(dead_code))]
pub(super) fn parse_ps_tty(output: &str) -> Option<(i32, String)> {
    let mut rows = Vec::new();
    for line in output.lines() {
        let Some((pid_text, rest)) = split_ws_once(line) else {
            continue;
        };
        let Some((stat, name_raw)) = split_ws_once(rest) else {
            continue;
        };
        let Ok(pid) = pid_text.parse::<i32>() else {
            continue;
        };
        let name = name_raw.trim();
        if pid > 0 && !name.is_empty() {
            rows.push((pid, name.to_string(), stat.contains('+')));
        }
    }
    if let Some((pid, name, _)) = rows
        .iter()
        .filter(|row| row.2 && is_interactive_shell(&row.1))
        .max_by_key(|row| row.0)
    {
        return Some((*pid, name.clone()));
    }
    if let Some((pid, name, _)) = rows.iter().filter(|row| row.2).max_by_key(|row| row.0) {
        return Some((*pid, name.clone()));
    }
    if let Some((pid, name, _)) = rows
        .iter()
        .filter(|row| is_interactive_shell(&row.1))
        .max_by_key(|row| row.0)
    {
        return Some((*pid, name.clone()));
    }
    let (pid, name, _) = rows.last()?;
    Some((*pid, name.clone()))
}
