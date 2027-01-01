use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{
    Descendant, MAX_DESCENDANTS, MAX_PROCESS_DEPTH, accept_directory, choose_descendant,
    is_interactive_shell,
};

pub(super) fn parse_proc_children_file(text: &str) -> Vec<i32> {
    text.split_whitespace()
        .filter_map(|token| token.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .collect()
}

pub(super) fn proc_comm_name(text: &str) -> Option<String> {
    let name = text.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Parses `/proc/<pid>/stat` to determine whether the process belongs to the
/// controlling terminal's foreground process group (`tty_nr > 0 && tpgid > 0 && pgrp == tpgid`).
pub(super) fn parse_proc_stat_foreground(stat_text: &str) -> bool {
    let Some(close_paren) = stat_text.rfind(')') else {
        return false;
    };
    let tail = stat_text[close_paren + 1..].trim();
    let mut fields = tail.split_whitespace();
    let _state = fields.next();
    let _ppid = fields.next();
    let Some(pgrp) = fields.next().and_then(|v| v.parse::<i32>().ok()) else {
        return false;
    };
    let _session = fields.next();
    let Some(tty_nr) = fields.next().and_then(|v| v.parse::<i32>().ok()) else {
        return false;
    };
    let Some(tpgid) = fields.next().and_then(|v| v.parse::<i32>().ok()) else {
        return false;
    };
    tty_nr > 0 && tpgid > 0 && pgrp == tpgid
}

pub(super) fn proc_children_at(proc_root: &Path, parent: i32) -> Option<Vec<(i32, String, bool)>> {
    if parent <= 0 {
        return None;
    }
    let tasks = std::fs::read_dir(proc_root.join(parent.to_string()).join("task")).ok()?;
    let mut pids = BTreeSet::new();
    let mut saw_children_file = false;
    for task in tasks.flatten() {
        let path = task.path().join("children");
        if let Ok(text) = std::fs::read_to_string(path) {
            saw_children_file = true;
            pids.extend(parse_proc_children_file(&text));
        }
    }
    if !saw_children_file {
        return None;
    }
    let mut children = Vec::with_capacity(pids.len());
    for pid in pids {
        let pid_dir = proc_root.join(pid.to_string());
        let name = std::fs::read_to_string(pid_dir.join("comm"))
            .ok()
            .and_then(|text| proc_comm_name(&text))
            .unwrap_or_else(|| format!("pid-{pid}"));
        let foreground = std::fs::read_to_string(pid_dir.join("stat"))
            .ok()
            .is_some_and(|stat| parse_proc_stat_foreground(&stat));
        children.push((pid, name, foreground));
    }
    Some(children)
}

pub(super) fn collect_procfs_descendants_at(proc_root: &Path, root_pid: i32) -> Vec<Descendant> {
    let mut descendants = Vec::new();
    if root_pid <= 0 {
        return descendants;
    }
    let mut frontier = vec![root_pid];
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS {
                return descendants;
            }
            let Some(children) = proc_children_at(proc_root, parent) else {
                continue;
            };
            for (pid, name, foreground) in children {
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant {
                    pid,
                    depth,
                    name,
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

pub(super) fn read_procfs_cwd_at(proc_root: &Path, pid: i32) -> Option<PathBuf> {
    if pid <= 0 {
        return None;
    }
    let cwd_entry = proc_root.join(pid.to_string()).join("cwd");
    let path = std::fs::read_link(&cwd_entry).ok().or_else(|| {
        std::fs::read_to_string(&cwd_entry)
            .ok()
            .map(|text| PathBuf::from(text.trim()))
    })?;
    (!path.as_os_str().is_empty()).then_some(path)
}

pub(super) fn resolve_procfs_terminal_cwd_at(proc_root: &Path, root_pid: i32) -> Option<PathBuf> {
    let descendants = collect_procfs_descendants_at(proc_root, root_pid);
    if let Some(chosen) = choose_descendant(&descendants)
        && let Some(cwd) = read_procfs_cwd_at(proc_root, chosen.pid)
        && let Some(valid) = accept_directory(cwd, is_interactive_shell(&chosen.name))
    {
        return Some(valid);
    }
    for candidate in descendants.iter().rev() {
        if let Some(cwd) = read_procfs_cwd_at(proc_root, candidate.pid)
            && let Some(valid) = accept_directory(cwd, is_interactive_shell(&candidate.name))
        {
            return Some(valid);
        }
    }
    let root_cwd = read_procfs_cwd_at(proc_root, root_pid)?;
    accept_directory(root_cwd, false)
}
