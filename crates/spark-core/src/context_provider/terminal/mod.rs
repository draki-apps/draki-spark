use std::path::{Path, PathBuf};
#[cfg(not(target_os = "windows"))]
use std::sync::OnceLock;

use super::FrontmostAppRef;

#[cfg(any(target_os = "linux", test))]
mod linux_proc;
mod unix_parsers;
#[cfg(any(target_os = "windows", test))]
mod windows_cwd;

use unix_parsers::*;

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) const MAX_PROCESS_DEPTH: u8 = 5;
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) const MAX_DESCENDANTS: usize = 64;
#[cfg(not(target_os = "windows"))]
const MAX_PGREP_QUERIES: usize = 8;

#[cfg_attr(target_os = "windows", allow(dead_code))]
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

#[cfg_attr(target_os = "windows", allow(dead_code))]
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

pub(super) fn probe_terminal_cwd(app: &FrontmostAppRef) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        app.pid.and_then(windows_cwd::probe_windows_terminal_cwd)
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(script) = front_tab_script(app) {
            cwd_from_tty_script(script).or_else(|| app.pid.and_then(cwd_from_process_tree))
        } else {
            app.pid.and_then(cwd_from_process_tree)
        }
    }
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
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

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn cwd_from_tty_script(script: &str) -> Option<PathBuf> {
    let output = super::platform::run_osascript(script, super::platform::APPLESCRIPT_TIMEOUT)?;
    let tty_spec = sanitize_tty_spec(&output)?;
    let (pid, name) = foreground_on_tty(tty_spec)?;
    let cwd = read_process_cwd(pid)?;
    accept_directory(cwd, is_interactive_shell(&name))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Descendant {
    pub pid: i32,
    pub depth: u8,
    pub name: String,
    pub foreground: bool,
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn cwd_from_process_tree(root_pid: i32) -> Option<PathBuf> {
    if root_pid <= 0 {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(cwd) = linux_proc::resolve_procfs_terminal_cwd_at(Path::new("/proc"), root_pid)
        {
            return Some(cwd);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let descendants = collect_descendants(root_pid);
        let chosen = choose_descendant(&descendants)?;
        let cwd = read_process_cwd(chosen.pid)?;
        accept_directory(cwd, is_interactive_shell(&chosen.name))
    }
    #[cfg(target_os = "windows")]
    {
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn collect_descendants(root_pid: i32) -> Vec<Descendant> {
    #[cfg(target_os = "linux")]
    {
        let proc_desc = linux_proc::collect_procfs_descendants_at(Path::new("/proc"), root_pid);
        if !proc_desc.is_empty() {
            return proc_desc;
        }
    }
    if let Some(ps_bytes) = super::platform::run_command(
        "/bin/ps",
        &["-axo", "pid=,ppid=,stat=,comm="],
        super::platform::AUX_COMMAND_TIMEOUT,
    ) {
        let tree = collect_ps_descendants(&String::from_utf8_lossy(&ps_bytes), root_pid);
        if !tree.is_empty() {
            return tree;
        }
    }
    let mut descendants = Vec::new();
    let mut frontier = vec![root_pid];
    let mut queries = 0_usize;
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS || queries >= MAX_PGREP_QUERIES {
                return descendants;
            }
            queries += 1;
            for (pid, name) in children_of(parent) {
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant {
                    pid,
                    depth,
                    name,
                    foreground: false,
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

pub(super) fn choose_descendant(descendants: &[Descendant]) -> Option<&Descendant> {
    let shells_exist = descendants
        .iter()
        .any(|item| is_interactive_shell(&item.name));
    descendants
        .iter()
        .filter(|item| !shells_exist || is_interactive_shell(&item.name))
        .max_by_key(|item| (item.foreground, item.depth, item.pid))
}

pub(super) fn is_interactive_shell(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let base = base.strip_prefix('-').unwrap_or(base);
    let stem = if base.len() > 4 && base[base.len() - 4..].eq_ignore_ascii_case(".exe") {
        &base[..base.len() - 4]
    } else {
        base
    };
    matches!(
        stem.to_ascii_lowercase().as_str(),
        "zsh" | "bash" | "fish" | "nu" | "sh" | "tmux" | "pwsh" | "powershell" | "cmd"
    )
}

#[cfg_attr(all(target_os = "windows", not(test)), allow(dead_code))]
pub(super) fn accept_directory(path: PathBuf, allow_root: bool) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || super::paths::path_has_control_chars(&path) || !path.is_dir()
    {
        return None;
    }
    if path == Path::new("/") && !allow_root {
        return None;
    }
    Some(path)
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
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
        linux_proc::read_procfs_cwd_at(Path::new("/proc"), pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

#[cfg(not(target_os = "windows"))]
fn children_of(parent: i32) -> Vec<(i32, String)> {
    if parent <= 0 {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    if let Some(children) = linux_proc::proc_children_at(Path::new("/proc"), parent) {
        return children.into_iter().map(|(p, n, _)| (p, n)).collect();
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

#[cfg(not(target_os = "windows"))]
fn pgrep_program() -> &'static str {
    static PGREP: OnceLock<&'static str> = OnceLock::new();
    PGREP.get_or_init(|| {
        if Path::new("/usr/bin/pgrep").is_file() {
            "/usr/bin/pgrep"
        } else {
            "pgrep"
        }
    })
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
fn foreground_on_tty(tty_spec: &str) -> Option<(i32, String)> {
    let bytes = super::platform::run_command(
        "/bin/ps",
        &["-t", tty_spec, "-o", "pid=,stat=,comm="],
        super::platform::AUX_COMMAND_TIMEOUT,
    )?;
    parse_ps_tty(&String::from_utf8_lossy(&bytes))
}

#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cwd_from_lsof(pid: i32) -> Option<PathBuf> {
    if pid <= 0 {
        return None;
    }
    let bytes = super::platform::run_command(
        "/usr/sbin/lsof",
        &["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"],
        super::platform::AUX_COMMAND_TIMEOUT,
    )?;
    parse_lsof_cwd(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod tests;
