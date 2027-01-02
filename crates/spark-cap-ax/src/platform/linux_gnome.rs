use serde::Deserialize;
use spark_plugin_sdk::macos_ax::AxCallError;
#[cfg(target_os = "linux")]
use spark_plugin_sdk::macos_ax::PlatformAccess;

#[cfg(target_os = "linux")]
use super::run_linux_cmd;
use crate::WindowInfo;
use crate::types::{AxRect, DisplayInfo, ScreenRect};
use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GnomeEvalState {
    LockedDown,
    Unavailable,
}

#[derive(Debug, Deserialize)]
struct GnomeWinJson {
    #[serde(default)]
    id: u32,
    #[serde(default)]
    pid: i32,
    #[serde(default)]
    title: String,
    #[serde(default)]
    wm_class: String,
    #[serde(default)]
    app_name: String,
    #[serde(default)]
    app_id: String,
    #[serde(default)]
    minimized: bool,
}

#[derive(Debug, Deserialize)]
struct GnomeMonJson {
    #[serde(default)]
    id: u32,
    #[serde(default)]
    primary: bool,
    #[serde(default = "default_scale")]
    scale: f64,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    work_x: f64,
    work_y: f64,
    work_w: f64,
    work_h: f64,
}

const fn default_scale() -> f64 {
    1.0
}

#[derive(Debug, Deserialize)]
struct GnomeRectJson {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

pub(crate) fn parse_gnome_rect_json(raw_json: &str) -> Option<AxRect> {
    let r = serde_json::from_str::<GnomeRectJson>(raw_json).ok()?;
    (r.x.is_finite() && r.y.is_finite() && r.width > 0.0 && r.height > 0.0).then_some(AxRect {
        x: r.x,
        y: r.y,
        width: r.width,
        height: r.height,
    })
}

pub(crate) fn extract_gdbus_eval_payload(stdout: &str) -> Result<String, GnomeEvalState> {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return Err(GnomeEvalState::Unavailable);
    }
    if trimmed.starts_with("(false,") {
        return Err(GnomeEvalState::LockedDown);
    }
    let rest = trimmed
        .strip_prefix("(true,")
        .ok_or(GnomeEvalState::Unavailable)?;
    unquote_gvariant(rest.trim_end_matches(')').trim()).ok_or(GnomeEvalState::Unavailable)
}

pub(crate) fn unquote_gvariant(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim_end_matches(',');
    let quote = trimmed.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let inner = trimmed.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                out.push(esc);
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

pub(crate) fn parse_gnome_windows_json(
    raw_json: &str,
    self_pid: u32,
    self_names: &[&str],
) -> Vec<WindowInfo> {
    let Ok(items) = serde_json::from_str::<Vec<GnomeWinJson>>(raw_json) else {
        return Vec::new();
    };
    let mut per_pid = std::collections::HashMap::<i32, usize>::new();
    let mut out = Vec::new();
    for item in items {
        if item.pid <= 0 || is_decoration_title(&item.title) {
            continue;
        }
        let app_name = [&item.app_name, &item.wm_class, &item.title]
            .into_iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .unwrap_or_default()
            .to_owned();
        if is_own_process(item.pid, &app_name, self_pid, self_names) || is_system_chrome(&app_name)
        {
            continue;
        }
        let bundle = if !item.app_id.trim().is_empty() {
            item.app_id.trim().trim_end_matches(".desktop").to_owned()
        } else {
            item.wm_class.trim().to_owned()
        };
        let idx = per_pid.entry(item.pid).or_insert(0);
        let ax_index = *idx;
        *idx += 1;
        out.push(WindowInfo {
            app_name,
            title: item.title.trim().to_owned(),
            pid: item.pid,
            bundle_id: bundle,
            window_id: item.id,
            ax_index,
            minimized: item.minimized,
        });
    }
    out
}

pub(crate) fn parse_gnome_monitors_json(raw_json: &str) -> Vec<DisplayInfo> {
    let Ok(mut items) = serde_json::from_str::<Vec<GnomeMonJson>>(raw_json) else {
        return Vec::new();
    };
    items.retain(|m| m.width > 0.0 && m.height > 0.0 && m.work_w > 0.0 && m.work_h > 0.0);
    if !items.iter().any(|m| m.primary)
        && let Some(first) = items.first_mut()
    {
        first.primary = true;
    }
    let primary_h = items
        .iter()
        .find(|m| m.primary)
        .map(|m| m.height)
        .unwrap_or(0.0);
    if primary_h <= 0.0 {
        return Vec::new();
    }
    items
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let to_screen = |x: f64, y: f64, w: f64, h: f64| ScreenRect {
                x,
                y: primary_h - (y + h),
                width: w,
                height: h,
            };
            DisplayInfo {
                id: if m.id > 0 { m.id } else { idx as u32 + 1 },
                primary: m.primary,
                scale: if m.scale.is_finite() && m.scale > 0.0 {
                    m.scale
                } else {
                    1.0
                },
                frame: to_screen(m.x, m.y, m.width, m.height),
                visible_frame: to_screen(m.work_x, m.work_y, m.work_w, m.work_h),
                visible_ax: AxRect {
                    x: m.work_x,
                    y: m.work_y,
                    width: m.work_w,
                    height: m.work_h,
                },
            }
        })
        .collect()
}

pub(crate) fn wayland_degradation_error(operation: &str) -> AxCallError {
    AxCallError::Failed(format!(
        "GNOME Wayland restricts {operation} when org.gnome.Shell.Eval is disabled and no window-management extension is active"
    ))
}

#[cfg(target_os = "linux")]
pub(crate) fn linux_platform_access() -> PlatformAccess {
    let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .is_ok_and(|s| s.eq_ignore_ascii_case("wayland") || s.eq_ignore_ascii_case("x11"));
    if has_display {
        PlatformAccess::Ready
    } else {
        PlatformAccess::Unsupported
    }
}

#[cfg(target_os = "linux")]
fn is_wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|s| s.eq_ignore_ascii_case("wayland"))
}

#[cfg(target_os = "linux")]
fn call_shell_eval(script: &str) -> Result<String, GnomeEvalState> {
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
    extract_gdbus_eval_payload(&out)
}

#[cfg(target_os = "linux")]
fn call_windows_ext(method: &str, args: &[&str]) -> Option<String> {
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
    let raw = run_linux_cmd("gdbus", &cmd_args)?;
    unquote_gvariant(&raw).or(Some(raw))
}

#[cfg(target_os = "linux")]
pub(crate) fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    if !is_wayland_session()
        && let Ok(x11) = super::linux_x11::list_windows()
    {
        return Ok(x11);
    }
    let self_pid = std::process::id();
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own.as_str()] };
    if let Some(ext_json) = call_windows_ext("List", &[]) {
        return Ok(parse_gnome_windows_json(&ext_json, self_pid, own_refs));
    }
    let script = "(() => { const t = Shell.WindowTracker.get_default(); return JSON.stringify(global.get_window_actors().map(a => a.meta_window).filter(w => w && w.get_window_type() === 0).map(w => { const app = t ? t.get_window_app(w) : null; return { id: w.get_stable_sequence(), pid: w.get_pid(), title: w.get_title() || '', wm_class: w.get_wm_class() || '', app_name: app ? app.get_name() : '', app_id: app ? app.get_id() : (w.get_gtk_application_id() || ''), minimized: !!w.minimized }; })); })()";
    match call_shell_eval(script) {
        Ok(json) => Ok(parse_gnome_windows_json(&json, self_pid, own_refs)),
        Err(GnomeEvalState::LockedDown) if is_wayland_session() => {
            Err(wayland_degradation_error("window listing"))
        }
        Err(_) => super::linux_x11::list_windows()
            .map_err(|_| wayland_degradation_error("window listing")),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn list_screens() -> Result<Vec<DisplayInfo>, AxCallError> {
    if !is_wayland_session()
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
    if let Ok(xrandr) = super::linux_x11::list_screens()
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
    if !is_wayland_session()
        && let Ok(focused) = super::linux_x11::focus_window(pid, title_hint, window_id)
    {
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
        Err(_) => super::linux_x11::focus_window(pid, title_hint, window_id)
            .map_err(|_| wayland_degradation_error("window focus")),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    if !is_wayland_session()
        && let Ok(rect) = super::linux_x11::front_window_frame(pid)
    {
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
    super::linux_x11::front_window_frame(pid)
        .map_err(|_| wayland_degradation_error("window frame read"))
}

pub(crate) fn build_gnome_set_frame_script(pid: i32, rect: AxRect) -> String {
    let (x, y, w, h) = (
        rect.x.round() as i32,
        rect.y.round() as i32,
        (rect.width.round() as i32).max(1),
        (rect.height.round() as i32).max(1),
    );
    format!(
        "(() => {{ const f = global.display.get_focus_window(); let t = (f && f.get_pid() === {pid}) ? f : null; if (!t) {{ for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (w && w.get_window_type() === 0 && w.get_pid() === {pid}) {{ t = w; break; }} }} }} if (!t) return 'miss'; if (t.minimized) t.unminimize(); const isMax = typeof t.is_maximized === 'function' ? t.is_maximized() : (typeof t.get_maximized === 'function' && t.get_maximized() !== 0); if (isMax) {{ if (typeof t.is_maximized === 'function') t.unmaximize(); else t.unmaximize(3); }} t.move_resize_frame(true, {x}, {y}, {w}, {h}); return 'ok'; }})()"
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn set_front_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    if !is_wayland_session() && super::linux_x11::set_front_window_frame(pid, rect).is_ok() {
        return Ok(());
    }
    let script = build_gnome_set_frame_script(pid, rect);
    match call_shell_eval(&script) {
        Ok(res) if res == "ok" => Ok(()),
        Ok(_) => Err(AxCallError::Failed(
            "couldn't find a window for that application".into(),
        )),
        Err(_) => super::linux_x11::set_front_window_frame(pid, rect)
            .map_err(|_| wayland_degradation_error("window tiling")),
    }
}
