use serde::Deserialize;
use spark_plugin_sdk::macos_ax::AxCallError;

use crate::WindowInfo;
use crate::sanitize::{
    MAX_AX_APP_NAME_CHARS, MAX_AX_BUNDLE_ID_CHARS, MAX_AX_TITLE_CHARS, MAX_DISPLAYS,
    MAX_LISTED_WINDOWS, sanitize_ax_text,
};
use crate::types::{AxRect, DisplayInfo, ScreenRect};
use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

const MAX_GVARIANT_BYTES: usize = 256 * 1024;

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
    if trimmed.is_empty() || trimmed.len() > MAX_GVARIANT_BYTES {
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
    if raw.len() > MAX_GVARIANT_BYTES {
        return None;
    }
    let trimmed = raw
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim_end_matches(',')
        .trim();
    let quote = trimmed.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let inner = trimmed.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::with_capacity(inner.len().min(MAX_GVARIANT_BYTES));
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('0') => {}
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(esc) if esc != '\0' => out.push(esc),
                _ => {}
            }
        } else if ch != '\0' {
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
        if out.len() >= MAX_LISTED_WINDOWS {
            break;
        }
        let clean_title = sanitize_ax_text(&item.title, MAX_AX_TITLE_CHARS);
        if item.pid <= 0 || is_decoration_title(&clean_title) {
            continue;
        }
        let app_name = [&item.app_name, &item.wm_class, &clean_title]
            .into_iter()
            .map(|s| sanitize_ax_text(s, MAX_AX_APP_NAME_CHARS))
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        if is_own_process(item.pid, &app_name, self_pid, self_names) || is_system_chrome(&app_name)
        {
            continue;
        }
        let raw_bundle = if !item.app_id.trim().is_empty() {
            item.app_id.trim().trim_end_matches(".desktop")
        } else {
            item.wm_class.trim()
        };
        let bundle = sanitize_ax_text(raw_bundle, MAX_AX_BUNDLE_ID_CHARS);
        let idx = per_pid.entry(item.pid).or_insert(0);
        let ax_index = *idx;
        *idx += 1;
        out.push(WindowInfo {
            app_name,
            title: clean_title,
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
    items.retain(|m| {
        m.x.is_finite()
            && m.y.is_finite()
            && m.work_x.is_finite()
            && m.work_y.is_finite()
            && m.width > 0.0
            && m.height > 0.0
            && m.work_w > 0.0
            && m.work_h > 0.0
    });
    items.truncate(MAX_DISPLAYS);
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

fn clamp_frame_i32(value: f64) -> i32 {
    if value.is_finite() {
        value.round().clamp(-1_000_000.0, 1_000_000.0) as i32
    } else {
        0
    }
}

pub(crate) fn build_gnome_set_frame_script(pid: i32, rect: AxRect) -> String {
    let (x, y, w, h) = (
        clamp_frame_i32(rect.x),
        clamp_frame_i32(rect.y),
        clamp_frame_i32(rect.width).max(1),
        clamp_frame_i32(rect.height).max(1),
    );
    format!(
        "(() => {{ const f = global.display.get_focus_window(); let t = (f && f.get_pid() === {pid}) ? f : null; if (!t) {{ for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (w && w.get_window_type() === 0 && w.get_pid() === {pid}) {{ t = w; break; }} }} }} if (!t) return 'miss'; if (t.minimized) t.unminimize(); const isMax = typeof t.is_maximized === 'function' ? t.is_maximized() : (typeof t.get_maximized === 'function' && t.get_maximized() !== 0); if (isMax) {{ if (typeof t.is_maximized === 'function') t.unmaximize(); else t.unmaximize(3); }} t.move_resize_frame(true, {x}, {y}, {w}, {h}); return 'ok'; }})()"
    )
}
