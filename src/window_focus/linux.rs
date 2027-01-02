#[cfg(all(target_os = "linux", not(test)))]
use std::time::Duration;

use super::FrontmostApp;

#[cfg(all(target_os = "linux", not(test)))]
const PROBE_TIMEOUT: Duration = Duration::from_millis(120);

#[cfg(all(target_os = "linux", not(test)))]
const GNOME_FRONTMOST_EVAL: &str = r#"(() => {
  const w = global.display.get_focus_window();
  if (!w) return '';
  const tracker = Shell.WindowTracker.get_default();
  const app = tracker ? tracker.get_window_app(w) : null;
  const pid = w.get_pid();
  const seq = w.get_stable_sequence ? w.get_stable_sequence() : 0;
  const app_id = app ? app.get_id() : (w.get_gtk_application_id() || w.get_wm_class() || '');
  const title = w.get_title ? (w.get_title() || '') : '';
  const name = app ? app.get_name() : (w.get_wm_class() || title);
  return JSON.stringify({ pid, seq, app_id, name, title });
})()"#;

#[cfg(target_os = "linux")]
pub(in crate::window_focus) fn frontmost_app_with_handle()
-> Option<(FrontmostApp, u64, Option<String>)> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        let wayland = is_wayland_env(
            std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        );
        if wayland {
            if let Some(found) = query_gnome_wayland_frontmost() {
                return Some(found);
            }
            return query_x11_frontmost();
        }
        query_x11_frontmost().or_else(query_gnome_wayland_frontmost)
    }
}

pub(in crate::window_focus) fn is_wayland_env(
    wayland_display: Option<&str>,
    session_type: Option<&str>,
) -> bool {
    wayland_display.is_some_and(|val| !val.trim().is_empty())
        || session_type.is_some_and(|val| val.trim().eq_ignore_ascii_case("wayland"))
}

pub(in crate::window_focus) fn normalize_linux_app_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.strip_suffix(".desktop").unwrap_or(trimmed).trim();
    (!normalized.is_empty()).then(|| normalized.to_owned())
}

pub(in crate::window_focus) fn parse_xprop_active_window_id(stdout: &str) -> Option<u64> {
    let rhs = stdout
        .split_once('#')
        .map(|(_, rest)| rest)
        .or_else(|| stdout.split_once('=').map(|(_, rest)| rest))
        .unwrap_or(stdout);
    for token in rhs.split([',', ' ', '\t', '\n', '\r']) {
        let token = token.trim();
        if let Some(hex) = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            && let Ok(id) = u64::from_str_radix(hex, 16)
            && id != 0
        {
            return Some(id);
        }
    }
    None
}

pub(in crate::window_focus) fn parse_xprop_window_props(
    stdout: &str,
) -> (Option<i32>, Option<String>, Option<String>) {
    let mut pid = None;
    let mut wm_class = None;
    let mut title = None;
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("_NET_WM_PID") {
            if let Some((_, rhs)) = rest.split_once('=') {
                pid = rhs
                    .trim()
                    .parse::<i32>()
                    .ok()
                    .filter(|val| *val > 0)
                    .or(pid);
            }
        } else if let Some(rest) = trimmed.strip_prefix("WM_CLASS") {
            if let Some((_, rhs)) = rest.split_once('=') {
                let quoted = extract_quoted_strings(rhs);
                if let Some(chosen) = quoted.last().or_else(|| quoted.first())
                    && !chosen.trim().is_empty()
                {
                    wm_class = Some(chosen.trim().to_owned());
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("_NET_WM_NAME") {
            if let Some((_, rhs)) = rest.split_once('=')
                && let Some(first) = extract_quoted_strings(rhs).into_iter().next()
                && !first.trim().is_empty()
            {
                title = Some(first.trim().to_owned());
            }
        } else if title.is_none()
            && let Some(rest) = trimmed.strip_prefix("WM_NAME")
            && let Some((_, rhs)) = rest.split_once('=')
            && let Some(first) = extract_quoted_strings(rhs).into_iter().next()
            && !first.trim().is_empty()
        {
            title = Some(first.trim().to_owned());
        }
    }
    (pid, wm_class, title)
}

fn extract_quoted_strings(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut current = String::new();
        while let Some(next) = chars.next() {
            if next == '\\' {
                if let Some(escaped) = chars.next() {
                    current.push(escaped);
                }
            } else if next == '"' {
                break;
            } else {
                current.push(next);
            }
        }
        out.push(current);
    }
    out
}

#[derive(serde::Deserialize)]
struct GnomeFocusPayload {
    #[serde(default)]
    pid: i32,
    #[serde(default)]
    seq: u64,
    #[serde(default)]
    app_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    title: String,
}

pub(in crate::window_focus) fn parse_gdbus_frontmost_tuple(
    stdout: &str,
) -> Option<(FrontmostApp, u64, Option<String>)> {
    let trimmed = stdout.trim();
    if !trimmed.starts_with("(true,") {
        return None;
    }
    let json_text = unquote_gvariant_string(trimmed.strip_prefix("(true,")?.trim_end_matches(')'))?;
    if json_text.trim().is_empty() {
        return None;
    }
    let payload: GnomeFocusPayload = serde_json::from_str(&json_text).ok()?;
    let bundle_id = normalize_linux_app_id(&payload.app_id);
    let name = (!payload.name.trim().is_empty()).then(|| payload.name.trim().to_owned());
    let title = (!payload.title.trim().is_empty()).then(|| payload.title.trim().to_owned());
    if payload.pid <= 0 && bundle_id.is_none() && name.is_none() {
        return None;
    }
    Some((
        FrontmostApp {
            pid: payload.pid,
            bundle_id,
            name,
        },
        payload.seq,
        title,
    ))
}

fn unquote_gvariant_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let quote = trimmed
        .chars()
        .next()
        .filter(|ch| matches!(ch, '\'' | '"'))?;
    let inner = trimmed.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(escaped) = chars.next() {
                out.push(escaped);
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

pub(in crate::window_focus) fn merge_linux_identity(
    pid: i32,
    app_id: Option<String>,
    name: Option<String>,
    proc_comm: Option<&str>,
    proc_exe: Option<&str>,
) -> Option<FrontmostApp> {
    let comm = proc_comm.map(str::trim).filter(|val| !val.is_empty());
    let exe = proc_exe.map(str::trim).filter(|val| !val.is_empty());
    let exe_base = exe
        .and_then(|path| path.rsplit('/').next())
        .filter(|s| !s.is_empty());
    let bundle_id = app_id
        .and_then(|val| normalize_linux_app_id(&val))
        .or_else(|| exe.map(ToOwned::to_owned))
        .or_else(|| comm.map(ToOwned::to_owned));
    let resolved_name = name
        .map(|val| val.trim().to_owned())
        .filter(|val| !val.is_empty())
        .or_else(|| comm.map(ToOwned::to_owned))
        .or_else(|| exe_base.map(ToOwned::to_owned));
    if pid <= 0 && bundle_id.is_none() && resolved_name.is_none() {
        return None;
    }
    Some(FrontmostApp {
        pid,
        bundle_id,
        name: resolved_name,
    })
}

#[cfg(all(target_os = "linux", not(test)))]
fn read_proc_identity(pid: i32) -> (Option<String>, Option<String>) {
    if pid <= 0 {
        return (None, None);
    }
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .map(|path| path.to_string_lossy().into_owned())
        .filter(|text| !text.is_empty());
    (comm, exe)
}

#[cfg(all(target_os = "linux", not(test)))]
fn query_gnome_wayland_frontmost() -> Option<(FrontmostApp, u64, Option<String>)> {
    let out = run_timed(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            "org.gnome.Shell",
            "--object-path",
            "/org/gnome/Shell",
            "--method",
            "org.gnome.Shell.Eval",
            GNOME_FRONTMOST_EVAL,
        ],
    )?;
    let (parsed, seq, title) = parse_gdbus_frontmost_tuple(&out)?;
    let (comm, exe) = read_proc_identity(parsed.pid);
    let merged = merge_linux_identity(
        parsed.pid,
        parsed.bundle_id,
        parsed.name,
        comm.as_deref(),
        exe.as_deref(),
    )?;
    Some((merged, seq, title))
}

#[cfg(all(target_os = "linux", not(test)))]
fn query_x11_frontmost() -> Option<(FrontmostApp, u64, Option<String>)> {
    let root_out = run_timed("xprop", &["-root", "-notype", "_NET_ACTIVE_WINDOW"])?;
    let win_id = parse_xprop_active_window_id(&root_out)?;
    let hex_id = format!("0x{win_id:x}");
    let props_out = run_timed(
        "xprop",
        &[
            "-id",
            &hex_id,
            "-notype",
            "_NET_WM_PID",
            "WM_CLASS",
            "_NET_WM_NAME",
            "WM_NAME",
        ],
    )?;
    let (pid_opt, wm_class, title) = parse_xprop_window_props(&props_out);
    let pid = pid_opt.unwrap_or(0);
    let (comm, exe) = read_proc_identity(pid);
    let display_name = wm_class.clone().or(comm.clone()).or(title.clone());
    let merged =
        merge_linux_identity(pid, wm_class, display_name, comm.as_deref(), exe.as_deref())?;
    Some((merged, win_id, title))
}

#[cfg(all(target_os = "linux", not(test)))]
fn run_timed(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let started = std::time::Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() >= PROBE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(8)),
            Err(_) => break false,
        }
    };
    let bytes = reader.join().ok()?;
    ok.then(|| String::from_utf8_lossy(&bytes).into_owned())
}
