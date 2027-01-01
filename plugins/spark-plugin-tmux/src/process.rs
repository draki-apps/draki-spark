//! Process-tree parsing from a single `ps -A -o pid=,ppid=,comm=` snapshot.

use std::collections::{HashMap, HashSet};

/// `ps` arguments accepted by both BSD (macOS) and procps (Linux).
pub(crate) const PS_TREE_ARGS: &[&str] = &["-A", "-o", "pid=,ppid=,comm="];
/// `ghostty -> login -> zsh -> tmux` is depth 3; one extra level covers wrappers.
pub(crate) const MAX_DEPTH: usize = 4;
const MAX_VISITED: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProcRow {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
}

/// Parses `pid ppid comm` rows. `comm` keeps embedded spaces (macOS app bundles).
pub(crate) fn parse_ps_tree(text: &str) -> Vec<ProcRow> {
    text.lines().filter_map(parse_row).collect()
}

fn parse_row(line: &str) -> Option<ProcRow> {
    let line = line.trim();
    let (pid, rest) = line.split_once(char::is_whitespace)?;
    let (ppid, name) = rest.trim_start().split_once(char::is_whitespace)?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some(ProcRow {
        pid: pid.parse().ok()?,
        ppid: ppid.parse().ok()?,
        name: name.to_owned(),
    })
}

/// True for a tmux *client*: `tmux`, `/path/to/tmux`, `-tmux`, or Linux's `tmux: client`.
/// The `tmux: server` daemon is excluded.
pub(crate) fn is_tmux_client(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name).trim();
    let base = base.strip_prefix('-').unwrap_or(base);
    if base == "tmux" {
        return true;
    }
    match base.strip_prefix("tmux:") {
        Some(role) => role.trim() != "server",
        None => false,
    }
}

/// tmux client pids in `root`'s subtree within `max_depth` levels, nearest first.
pub(crate) fn descendant_tmux_pids(rows: &[ProcRow], root: u32, max_depth: usize) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<&ProcRow>> = HashMap::new();
    for row in rows {
        if row.pid != row.ppid {
            children.entry(row.ppid).or_default().push(row);
        }
    }
    let mut found = Vec::new();
    let mut seen = HashSet::from([root]);
    let mut frontier = vec![root];
    for _ in 0..max_depth {
        let mut next = Vec::new();
        for parent in frontier {
            for child in children.get(&parent).into_iter().flatten() {
                if seen.len() >= MAX_VISITED || !seen.insert(child.pid) {
                    continue;
                }
                if is_tmux_client(&child.name) {
                    found.push(child.pid);
                }
                next.push(child.pid);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    found
}
