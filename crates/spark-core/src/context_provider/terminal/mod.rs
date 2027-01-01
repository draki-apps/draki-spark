use std::path::{Path, PathBuf};

use super::FrontmostAppRef;

const MAX_PROCESS_DEPTH: u8 = 3;
const MAX_DESCENDANTS: usize = 48;

const TERMINAL_TTY_SCRIPT: &str = r#"try
  tell application id "com.apple.Terminal"
    if (count of windows) is 0 then
      return ""
    end if
    return tty of selected tab of front window
  end tell
on error
  return ""
end try"#;

const ITERM_TTY_SCRIPT: &str = r#"try
  tell application id "com.googlecode.iterm2"
    if (count of windows) is 0 then
      return ""
    end if
    return tty of current session of current window
  end tell
on error
  return ""
end try"#;

pub(super) fn front_tab_script(app: &FrontmostAppRef) -> Option<&'static str> {
    if super::rules::has_bundle(app, "com.apple.Terminal")
        || (super::rules::bundle_missing(app) && super::rules::name_eq(app, "Terminal"))
    {
        return Some(TERMINAL_TTY_SCRIPT);
    }
    if super::rules::has_bundle(app, "com.googlecode.iterm2")
        || (super::rules::bundle_missing(app)
            && (super::rules::name_eq(app, "iTerm2") || super::rules::name_eq(app, "iTerm")))
    {
        return Some(ITERM_TTY_SCRIPT);
    }
    None
}

pub(super) fn cwd_from_tty_script(script: &str) -> Option<PathBuf> {
    let output = super::platform::run_osascript(script, super::platform::APPLESCRIPT_TIMEOUT)?;
    let tty = first_tty(&output)?;
    let (pid, name) = foreground_on_tty(tty)?;
    let cwd = read_process_cwd(pid)?;
    accept_directory(cwd, is_interactive_shell(&name))
}

fn first_tty(output: &str) -> Option<&str> {
    let line = output.lines().next()?.trim();
    if line.is_empty() || !line.contains("tty") {
        return None;
    }
    Some(line)
}

fn tty_arg(tty: &str) -> &str {
    tty.trim().strip_prefix("/dev/").unwrap_or(tty.trim())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Descendant {
    pid: i32,
    depth: u8,
    name: String,
}

pub(super) fn cwd_from_process_tree(root_pid: i32) -> Option<PathBuf> {
    if root_pid <= 0 {
        return None;
    }
    let descendants = collect_descendants(root_pid);
    let chosen = choose_descendant(&descendants)?;
    let cwd = read_process_cwd(chosen.pid)?;
    accept_directory(cwd, is_interactive_shell(&chosen.name))
}

fn collect_descendants(root_pid: i32) -> Vec<Descendant> {
    let mut descendants = Vec::new();
    let mut frontier = vec![root_pid];
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS {
                return descendants;
            }
            for (pid, name) in children_of(parent) {
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant { pid, depth, name });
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

fn choose_descendant(descendants: &[Descendant]) -> Option<&Descendant> {
    let shells_exist = descendants
        .iter()
        .any(|item| is_interactive_shell(&item.name));
    descendants
        .iter()
        .filter(|item| !shells_exist || is_interactive_shell(&item.name))
        .max_by_key(|item| (item.depth, item.pid))
}

fn is_interactive_shell(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = base.strip_prefix('-').unwrap_or(base);
    matches!(base, "zsh" | "bash" | "fish" | "nu" | "sh" | "tmux")
}

/// Parses `lsof -Fn` cwd output (`p<pid>`, `fcwd`, `n<path>`).
#[cfg(any(target_os = "macos", test))]
fn parse_lsof_cwd(output: &str) -> Option<PathBuf> {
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
            'n' if fd_is_cwd && rest.starts_with('/') => cwd = Some(PathBuf::from(rest)),
            _ => {}
        }
    }
    cwd
}

fn parse_pgrep_children(output: &str) -> Vec<(i32, String)> {
    let mut children = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((pid_text, name)) = line.split_once(char::is_whitespace) else {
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

fn parse_ps_tty(output: &str) -> Option<(i32, String)> {
    let mut rows = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(pid_text) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_text.parse::<i32>() else {
            continue;
        };
        let Some(stat) = parts.next() else {
            continue;
        };
        let Some(name) = parts.next() else {
            continue;
        };
        rows.push((pid, name.to_string(), stat.contains('+')));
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

fn accept_directory(path: PathBuf, allow_root: bool) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || !path.is_dir() {
        return None;
    }
    if path == Path::new("/") && !allow_root {
        return None;
    }
    Some(path)
}

fn read_process_cwd(pid: i32) -> Option<PathBuf> {
    if pid <= 0 {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(path) = super::platform::cwd_from_proc_pidinfo(pid)
            && !path.as_os_str().is_empty()
        {
            return Some(path);
        }
        cwd_from_lsof(pid)
    }
    #[cfg(target_os = "linux")]
    {
        cwd_from_procfs(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn cwd_from_procfs(pid: i32) -> Option<PathBuf> {
    let path = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

fn children_of(parent: i32) -> Vec<(i32, String)> {
    #[cfg(target_os = "linux")]
    if let Some(children) = linux_proc_children(parent) {
        return children;
    }
    let Some(bytes) = super::platform::run_command(
        pgrep_program(),
        &["-l", "-P", &parent.to_string()],
        super::platform::AUX_COMMAND_TIMEOUT,
    ) else {
        return Vec::new();
    };
    parse_pgrep_children(&String::from_utf8_lossy(&bytes))
}

fn pgrep_program() -> &'static str {
    if Path::new("/usr/bin/pgrep").is_file() {
        "/usr/bin/pgrep"
    } else {
        "pgrep"
    }
}

#[cfg(any(test, target_os = "linux"))]
fn parse_proc_children_file(text: &str) -> Vec<i32> {
    text.split_whitespace()
        .filter_map(|token| token.parse::<i32>().ok())
        .filter(|pid| *pid > 0)
        .collect()
}

#[cfg(any(test, target_os = "linux"))]
fn proc_comm_name(text: &str) -> Option<String> {
    let name = text.trim();
    if name.is_empty() {
        None
    } else {
        Some(name.to_owned())
    }
}

#[cfg(target_os = "linux")]
fn linux_proc_children(parent: i32) -> Option<Vec<(i32, String)>> {
    if parent <= 0 {
        return None;
    }
    let tasks = std::fs::read_dir(format!("/proc/{parent}/task")).ok()?;
    let mut pids = std::collections::BTreeSet::new();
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
    let mut children = Vec::new();
    for pid in pids {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm"))
            .ok()
            .and_then(|text| proc_comm_name(&text))
            .unwrap_or_else(|| format!("pid-{pid}"));
        children.push((pid, name));
    }
    Some(children)
}

fn foreground_on_tty(tty: &str) -> Option<(i32, String)> {
    let spec = tty_arg(tty).to_string();
    let bytes = super::platform::run_command(
        "/bin/ps",
        &["-t", &spec, "-o", "pid=,stat=,comm="],
        super::platform::AUX_COMMAND_TIMEOUT,
    )?;
    parse_ps_tty(&String::from_utf8_lossy(&bytes))
}

#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cwd_from_lsof(pid: i32) -> Option<PathBuf> {
    let bytes = super::platform::run_command(
        "/usr/sbin/lsof",
        &["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"],
        super::platform::AUX_COMMAND_TIMEOUT,
    )?;
    parse_lsof_cwd(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod tests;
