#[cfg(target_os = "linux")]
use spark_plugin_sdk::macos_ax::{AxCallError, PlatformAccess};

pub(crate) use super::linux_gnome_parse::{
    GnomeEvalState, build_gnome_set_frame_script, extract_gdbus_eval_payload,
    parse_gnome_monitors_json, parse_gnome_rect_json, parse_gnome_windows_json, unquote_gvariant,
    wayland_degradation_error,
};
#[cfg(target_os = "linux")]
use super::subprocess::CooldownFlag;
#[cfg(target_os = "linux")]
use super::{own_exe_name, run_linux_cmd};
#[cfg(target_os = "linux")]
use crate::WindowInfo;
#[cfg(target_os = "linux")]
use crate::types::{AxRect, DisplayInfo};

#[cfg(target_os = "linux")]
const EVAL_LOCKDOWN_TTL: std::time::Duration = std::time::Duration::from_secs(30);
#[cfg(target_os = "linux")]
const WINDOWS_EXT_TTL: std::time::Duration = std::time::Duration::from_secs(15);
#[cfg(target_os = "linux")]
static EVAL_LOCKED_COOLDOWN: CooldownFlag = CooldownFlag::new();
#[cfg(target_os = "linux")]
static WINDOWS_EXT_COOLDOWN: CooldownFlag = CooldownFlag::new();

#[cfg(target_os = "linux")]
pub(crate) fn linux_platform_access() -> PlatformAccess {
    use crate::sanitize::is_usable_display_env;

    let has_display = is_usable_display_env(std::env::var_os("DISPLAY").as_deref())
        || is_usable_display_env(std::env::var_os("WAYLAND_DISPLAY").as_deref())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| {
            let clean = s.trim();
            clean.eq_ignore_ascii_case("wayland") || clean.eq_ignore_ascii_case("x11")
        });
    if has_display {
        PlatformAccess::Ready
    } else {
        PlatformAccess::Unsupported
    }
}

#[cfg(target_os = "linux")]
fn is_wayland_session() -> bool {
    crate::sanitize::is_usable_display_env(std::env::var_os("WAYLAND_DISPLAY").as_deref())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.trim().eq_ignore_ascii_case("wayland"))
}

#[cfg(target_os = "linux")]
fn call_shell_eval(script: &str) -> Result<String, GnomeEvalState> {
    let now = std::time::Instant::now();
    if EVAL_LOCKED_COOLDOWN.is_active(now) {
        return Err(GnomeEvalState::LockedDown);
    }
    let out = run_linux_cmd(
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
            script,
        ],
    )
    .ok_or(GnomeEvalState::Unavailable)?;
    let res = extract_gdbus_eval_payload(&out);
    if res == Err(GnomeEvalState::LockedDown) {
        EVAL_LOCKED_COOLDOWN.trip(std::time::Instant::now(), EVAL_LOCKDOWN_TTL);
    }
    res
}

#[cfg(target_os = "linux")]
fn call_windows_ext(method: &str, args: &[&str]) -> Option<String> {
    if WINDOWS_EXT_COOLDOWN.is_active(std::time::Instant::now()) {
        return None;
    }
    let full = format!("org.gnome.Shell.Extensions.Windows.{method}");
    let mut cmd_args = vec![
        "call",
        "--session",
        "--dest",
        "org.gnome.Shell",
        "--object-path",
        "/org/gnome/Shell/Extensions/Windows",
        "--method",
        &full,
    ];
    cmd_args.extend_from_slice(args);
    let Some(raw) = run_linux_cmd("gdbus", &cmd_args) else {
        WINDOWS_EXT_COOLDOWN.trip(std::time::Instant::now(), WINDOWS_EXT_TTL);
        return None;
    };
    unquote_gvariant(&raw).or(Some(raw))
}

#[cfg(target_os = "linux")]
pub(crate) fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    let wayland = is_wayland_session();
    if !wayland && let Ok(x11) = super::linux_x11::list_windows() {
        return Ok(x11);
    }
    let self_pid = std::process::id();
    let own = own_exe_name();
    let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own] };
    if let Some(ext_json) = call_windows_ext("List", &[]) {
        return Ok(parse_gnome_windows_json(&ext_json, self_pid, own_refs));
    }
    let script = "(() => { const t = Shell.WindowTracker.get_default(); return JSON.stringify(global.get_window_actors().map(a => a.meta_window).filter(w => w && w.get_window_type() === 0).map(w => { const app = t ? t.get_window_app(w) : null; return { id: w.get_stable_sequence(), pid: w.get_pid(), title: w.get_title() || '', wm_class: w.get_wm_class() || '', app_name: app ? app.get_name() : '', app_id: app ? app.get_id() : (w.get_gtk_application_id() || ''), minimized: !!w.minimized }; })); })()";
    match call_shell_eval(script) {
        Ok(json) => Ok(parse_gnome_windows_json(&json, self_pid, own_refs)),
        Err(_) if !wayland => Err(AxCallError::Failed("wmctrl is not available on X11".into())),
        Err(GnomeEvalState::LockedDown) => Err(wayland_degradation_error("window listing")),
        Err(_) => super::linux_x11::list_windows()
            .map_err(|_| wayland_degradation_error("window listing")),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn list_screens() -> Result<Vec<DisplayInfo>, AxCallError> {
    let wayland = is_wayland_session();
    if !wayland
        && let Ok(screens) = super::linux_x11::list_screens()
        && !screens.is_empty()
    {
        return Ok(screens);
    }
    let script = "(() => { const ws = global.workspace_manager.get_active_workspace(); const p = global.display.get_primary_monitor(); return JSON.stringify(Main.layoutManager.monitors.map((m, i) => { const wa = ws.get_work_area_for_monitor(i); return { id: i + 1, primary: i === p, scale: global.display.get_monitor_scale(i) || 1, x: m.x, y: m.y, width: m.width, height: m.height, work_x: wa.x, work_y: wa.y, work_w: wa.width, work_h: wa.height }; })); })()";
    if let Ok(json) = call_shell_eval(script) {
        let parsed = parse_gnome_monitors_json(&json);
        if !parsed.is_empty() {
            return Ok(parsed);
        }
    }
    if wayland
        && let Ok(xrandr) = super::linux_x11::list_screens()
        && !xrandr.is_empty()
    {
        return Ok(xrandr);
    }
    Err(wayland_degradation_error("display layout inspection"))
}

#[cfg(target_os = "linux")]
pub(crate) fn focus_window(
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Result<String, AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid window target".into()));
    }
    let wayland = is_wayland_session();
    if !wayland && let Ok(focused) = super::linux_x11::focus_window(pid, title_hint, window_id) {
        return Ok(focused);
    }
    if window_id > 0 && call_windows_ext("Activate", &[&window_id.to_string()]).is_some() {
        let hint = title_hint.trim();
        return Ok(if hint.is_empty() { "window" } else { hint }.to_owned());
    }
    let script = format!(
        "(() => {{ let t = null; for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (!w) continue; if ({window_id} > 0 && w.get_stable_sequence() === {window_id}) {{ t = w; break; }} if (!t && w.get_pid() === {pid}) t = w; }} if (!t) return ''; if (t.minimized) t.unminimize(); t.activate(global.get_current_time()); return t.get_title() || 'window'; }})()"
    );
    match call_shell_eval(&script) {
        Ok(title) if !title.is_empty() => Ok(if title_hint.trim().is_empty() {
            title
        } else {
            title_hint.trim().to_owned()
        }),
        Ok(_) => Err(AxCallError::Failed("that window is no longer open".into())),
        Err(_) if !wayland => Err(AxCallError::Failed("couldn't focus X11 window".into())),
        Err(_) => super::linux_x11::focus_window(pid, title_hint, window_id)
            .map_err(|_| wayland_degradation_error("window focus")),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid application".into()));
    }
    let wayland = is_wayland_session();
    if !wayland && let Ok(rect) = super::linux_x11::front_window_frame(pid) {
        return Ok(rect);
    }
    let script = format!(
        "(() => {{ const f = global.display.get_focus_window(); let t = (f && f.get_pid() === {pid}) ? f : null; if (!t) {{ for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (w && w.get_window_type() === 0 && w.get_pid() === {pid}) {{ t = w; break; }} }} }} if (!t) return ''; const r = t.get_frame_rect(); return JSON.stringify({{ x: r.x, y: r.y, width: r.width, height: r.height }}); }})()"
    );
    if let Ok(json) = call_shell_eval(&script)
        && let Some(rect) = parse_gnome_rect_json(&json)
    {
        return Ok(rect);
    }
    if !wayland {
        return Err(AxCallError::Failed(
            "couldn't read X11 window geometry".into(),
        ));
    }
    super::linux_x11::front_window_frame(pid)
        .map_err(|_| wayland_degradation_error("window frame read"))
}

#[cfg(target_os = "linux")]
pub(crate) fn set_front_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid application".into()));
    }
    let wayland = is_wayland_session();
    if !wayland && super::linux_x11::set_front_window_frame(pid, rect).is_ok() {
        return Ok(());
    }
    let script = build_gnome_set_frame_script(pid, rect);
    match call_shell_eval(&script) {
        Ok(res) if res == "ok" => Ok(()),
        Ok(_) => Err(AxCallError::Failed(
            "couldn't find a window for that application".into(),
        )),
        Err(_) if !wayland => Err(AxCallError::Failed("couldn't move X11 window".into())),
        Err(_) => super::linux_x11::set_front_window_frame(pid, rect)
            .map_err(|_| wayland_degradation_error("window tiling")),
    }
}
