use std::sync::{Mutex, OnceLock};
#[cfg(any(target_os = "windows", target_os = "linux"))]
use std::time::Duration;

use crate::FrontmostAppRef;
#[cfg(target_os = "windows")]
use crate::SummonContext;

#[cfg(target_os = "windows")]
const WIN_FOCUS_TIMEOUT: Duration = Duration::from_millis(80);
#[cfg(target_os = "linux")]
const FOCUS_RESTORE_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct CapturedFocusTarget {
    pub window_handle: u64,
    pub pid: Option<i32>,
    pub app_id: Option<String>,
    pub window_title: Option<String>,
    pub focused_in_text_input: Option<bool>,
}

impl CapturedFocusTarget {
    pub(crate) fn matches_app(&self, app: &FrontmostAppRef) -> bool {
        let app_pid = app.pid.filter(|v| *v > 0);
        if let (Some(lhs), Some(rhs)) = (self.pid, app_pid) {
            return lhs == rhs;
        }
        if self.pid.is_none()
            && app_pid.is_none()
            && let (Some(lhs), Some(rhs)) = (self.app_id.as_deref(), app.bundle_id.as_deref())
        {
            let lhs_norm = lhs.trim().trim_end_matches(".desktop");
            let rhs_norm = rhs.trim().trim_end_matches(".desktop");
            return !lhs_norm.is_empty() && lhs_norm.eq_ignore_ascii_case(rhs_norm);
        }
        false
    }
}

fn focus_target_slot() -> &'static Mutex<CapturedFocusTarget> {
    static TARGET: OnceLock<Mutex<CapturedFocusTarget>> = OnceLock::new();
    TARGET.get_or_init(|| Mutex::new(CapturedFocusTarget::default()))
}

fn lock_focus_target() -> std::sync::MutexGuard<'static, CapturedFocusTarget> {
    focus_target_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
}

pub(crate) fn snapshot_focus_target() -> CapturedFocusTarget {
    lock_focus_target().clone()
}

pub(crate) fn remember_focus_target_with_title(
    window_handle: u64,
    pid: Option<i32>,
    app_id: Option<&str>,
    window_title: Option<&str>,
) {
    #[cfg(target_os = "windows")]
    let focused_in_text_input = (window_handle != 0).then(|| {
        crate::context_provider::win32_ffi::query_windows_focus(Some(window_handle as isize))
            .focused_in_text_input
    });
    #[cfg(not(target_os = "windows"))]
    let focused_in_text_input = None;

    let clean_text = |raw: Option<&str>| {
        raw.map(str::trim)
            .filter(|v| !v.is_empty() && !v.chars().any(char::is_control))
            .map(ToOwned::to_owned)
    };

    let mut guard = lock_focus_target();
    *guard = CapturedFocusTarget {
        window_handle,
        pid: pid.filter(|v| *v > 0),
        app_id: clean_text(app_id),
        window_title: clean_text(window_title),
        focused_in_text_input,
    };
}

pub(crate) fn pre_summon_hwnd_for(app: &FrontmostAppRef) -> Option<u64> {
    let snap = snapshot_focus_target();
    (snap.window_handle != 0 && snap.matches_app(app)).then_some(snap.window_handle)
}

pub(crate) fn pre_summon_title_for(app: &FrontmostAppRef) -> Option<String> {
    let snap = snapshot_focus_target();
    snap.matches_app(app).then_some(snap.window_title).flatten()
}

#[cfg(target_os = "windows")]
pub(crate) async fn detect_windows_focus_for_app(app: Option<FrontmostAppRef>) -> SummonContext {
    if let Some(ref target_app) = app {
        let snap = snapshot_focus_target();
        if !snap.matches_app(target_app) {
            return SummonContext::default();
        }
        if let Some(in_text) = snap.focused_in_text_input {
            return SummonContext {
                focused_in_text_input: in_text,
                frontmost_app: target_app.name.clone(),
                ..SummonContext::default()
            };
        }
        let Some(hwnd) = (snap.window_handle != 0).then_some(snap.window_handle as isize) else {
            return SummonContext::default();
        };
        return tokio::time::timeout(
            WIN_FOCUS_TIMEOUT,
            tokio::task::spawn_blocking(move || {
                crate::context_provider::win32_ffi::query_windows_focus(Some(hwnd))
            }),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    }
    tokio::time::timeout(
        WIN_FOCUS_TIMEOUT,
        tokio::task::spawn_blocking(|| {
            crate::context_provider::win32_ffi::query_windows_focus(None)
        }),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or_default()
}

pub(crate) fn restore_window_focus(
    window_handle: u64,
    pid: Option<i32>,
    app_id: Option<&str>,
) -> bool {
    #[cfg(target_os = "windows")]
    {
        let _ = app_id;
        crate::context_provider::win32_ffi::restore_windows_focus(window_handle, pid)
    }
    #[cfg(target_os = "linux")]
    {
        restore_linux_focus(window_handle, pid, app_id)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (window_handle, pid, app_id);
        false
    }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn format_x11_window_hex(window_handle: u64) -> Option<String> {
    u32::try_from(window_handle)
        .ok()
        .filter(|id| *id != 0)
        .map(|id| format!("0x{id:08x}"))
}

#[cfg(any(target_os = "linux", test))]
fn parse_valid_x11_hex_token(token: &str) -> Option<String> {
    let hex = token
        .strip_prefix("0x")
        .or_else(|| token.strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let id = u32::from_str_radix(hex, 16).ok().filter(|v| *v != 0)?;
    Some(format!("0x{id:08x}"))
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_wmctrl_window_for_pid(stdout: &str, target_pid: i32) -> Option<String> {
    (target_pid > 0).then_some(())?;
    stdout.lines().find_map(|line| {
        let mut c = line.split_whitespace();
        let (id, desk, pid) = (c.next()?, c.next()?, c.next()?);
        if desk == "-1" || pid.parse::<i32>().ok() != Some(target_pid) {
            return None;
        }
        parse_valid_x11_hex_token(id)
    })
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn gnome_activate_eval_script(window_handle: u64, pid: Option<i32>) -> Option<String> {
    let p = pid.filter(|v| *v > 0).unwrap_or(0);
    (window_handle != 0 || p != 0).then(|| {
        format!(
            "(() => {{ let t = null; for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (!w) continue; if ({window_handle} > 0 && w.get_stable_sequence() === {window_handle}) {{ t = w; break; }} if (!t && {p} > 0 && w.get_pid() === {p}) t = w; }} if (!t) return 'miss'; if (t.minimized) t.unminimize(); t.activate(global.get_current_time()); return 'ok'; }})()"
        )
    })
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn freedesktop_dbus_app_path(app_id: &str) -> Option<(String, String)> {
    let base = app_id.trim().trim_end_matches(".desktop");
    let valid = !base.starts_with('-')
        && base.split('.').count() >= 2
        && !base.contains('/')
        && base
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    valid.then(|| {
        (
            base.to_owned(),
            format!("/{}", base.replace('.', "/").replace('-', "_")),
        )
    })
}

#[cfg(target_os = "linux")]
fn restore_linux_focus(window_handle: u64, pid: Option<i32>, app_id: Option<&str>) -> bool {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .ok()
            .is_some_and(|s| s.eq_ignore_ascii_case("wayland"));
    if wayland && restore_gnome_focus(window_handle, pid, app_id) {
        return true;
    }
    restore_x11_focus(window_handle, pid)
        || (!wayland && restore_gnome_focus(window_handle, pid, app_id))
}

#[cfg(target_os = "linux")]
fn gdbus_session_call(dest: &str, path: &str, method: &str, arg: &str) -> Option<String> {
    if dest.starts_with('-') || !path.starts_with('/') || method.starts_with('-') {
        return None;
    }
    crate::context_provider::run_command_utf8(
        "gdbus",
        &[
            "call",
            "--session",
            "--dest",
            dest,
            "--object-path",
            path,
            "--method",
            method,
            arg,
        ],
        FOCUS_RESTORE_TIMEOUT,
    )
}

#[cfg(target_os = "linux")]
fn restore_gnome_focus(window_handle: u64, pid: Option<i32>, app_id: Option<&str>) -> bool {
    if let Ok(seq) = u32::try_from(window_handle)
        && seq > 0
        && gdbus_session_call(
            "org.gnome.Shell",
            "/org/gnome/Shell/Extensions/Windows",
            "org.gnome.Shell.Extensions.Windows.Activate",
            &seq.to_string(),
        )
        .is_some()
    {
        return true;
    }
    if let Some(script) = gnome_activate_eval_script(window_handle, pid)
        && gdbus_session_call(
            "org.gnome.Shell",
            "/org/gnome/Shell",
            "org.gnome.Shell.Eval",
            &script,
        )
        .is_some_and(|out| out.contains("true") && out.contains("ok"))
    {
        return true;
    }
    app_id
        .and_then(freedesktop_dbus_app_path)
        .is_some_and(|(bus, path)| {
            gdbus_session_call(&bus, &path, "org.freedesktop.Application.Activate", "{}").is_some()
        })
}

#[cfg(target_os = "linux")]
fn restore_x11_focus(window_handle: u64, pid: Option<i32>) -> bool {
    use crate::context_provider::run_command_utf8 as run;
    let hex = format_x11_window_hex(window_handle).or_else(|| {
        parse_wmctrl_window_for_pid(&run("wmctrl", &["-lp"], FOCUS_RESTORE_TIMEOUT)?, pid?)
    });
    if let Some(ref id) = hex
        && (run("wmctrl", &["-i", "-a", id], FOCUS_RESTORE_TIMEOUT).is_some()
            || run(
                "xdotool",
                &["windowactivate", "--", id],
                FOCUS_RESTORE_TIMEOUT,
            )
            .is_some())
    {
        return true;
    }
    pid.filter(|v| *v > 0).is_some_and(|p| {
        run(
            "xdotool",
            &[
                "search",
                "--onlyvisible",
                "--pid",
                &p.to_string(),
                "windowactivate",
            ],
            FOCUS_RESTORE_TIMEOUT,
        )
        .is_some()
    })
}

#[cfg(test)]
pub(crate) struct FocusSlotTestGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    previous: CapturedFocusTarget,
}

#[cfg(test)]
impl FocusSlotTestGuard {
    pub(crate) fn acquire() -> Self {
        static TEST_LOCK: Mutex<()> = Mutex::new(());
        let lock = TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        let previous = std::mem::take(&mut *lock_focus_target());
        Self {
            _lock: lock,
            previous,
        }
    }
}

#[cfg(test)]
impl Drop for FocusSlotTestGuard {
    fn drop(&mut self) {
        *lock_focus_target() = self.previous.clone();
    }
}
