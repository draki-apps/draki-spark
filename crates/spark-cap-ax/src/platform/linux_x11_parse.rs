use crate::WindowInfo;
use crate::sanitize::{
    MAX_AX_APP_NAME_CHARS, MAX_AX_BUNDLE_ID_CHARS, MAX_AX_TITLE_CHARS, MAX_DISPLAYS,
    MAX_LISTED_WINDOWS, sanitize_ax_text,
};
use crate::types::{AxRect, DisplayInfo, ScreenRect};
use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct X11WindowRow {
    pub window_id: u32,
    pub pid: i32,
    pub rect: AxRect,
    pub title: String,
}

fn next_ws_token(rest: &str) -> Option<(&str, &str)> {
    let trimmed = rest.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    Some((&trimmed[..end], &trimmed[end..]))
}

pub(crate) fn parse_wmctrl_lpg(stdout: &str) -> Vec<X11WindowRow> {
    stdout
        .lines()
        .filter_map(|line| {
            let (id_tok, r) = next_ws_token(line)?;
            let (desk, r) = next_ws_token(r)?;
            let (pid_tok, r) = next_ws_token(r)?;
            let (xt, r) = next_ws_token(r)?;
            let (yt, r) = next_ws_token(r)?;
            let (wt, r) = next_ws_token(r)?;
            let (ht, r) = next_ws_token(r)?;
            let (_host, tail) = next_ws_token(r)?;
            if desk == "-1" {
                return None;
            }
            let hex = id_tok
                .strip_prefix("0x")
                .or_else(|| id_tok.strip_prefix("0X"))?;
            let window_id = u32::from_str_radix(hex, 16).ok().filter(|v| *v != 0)?;
            let pid = pid_tok.parse::<i32>().ok().filter(|v| *v > 0)?;
            let (x, y, w, h) = (
                xt.parse::<f64>().ok().filter(|v| v.is_finite())?,
                yt.parse::<f64>().ok().filter(|v| v.is_finite())?,
                wt.parse::<f64>().ok().filter(|v| v.is_finite())?,
                ht.parse::<f64>().ok().filter(|v| v.is_finite())?,
            );
            // Keep interior whitespace runs in X11 titles while stripping control chars and capping length.
            let raw_title = tail.trim();
            if raw_title.is_empty() || is_decoration_title(raw_title) {
                return None;
            }
            let title: String = raw_title
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_AX_TITLE_CHARS)
                .collect();
            (!is_decoration_title(&title)).then_some(X11WindowRow {
                window_id,
                pid,
                rect: AxRect {
                    x,
                    y,
                    width: w.max(1.0),
                    height: h.max(1.0),
                },
                title,
            })
        })
        .take(MAX_LISTED_WINDOWS)
        .collect()
}

pub(crate) fn rows_to_window_infos<F>(
    rows: &[X11WindowRow],
    self_pid: u32,
    self_names: &[&str],
    mut lookup_app: F,
) -> Vec<WindowInfo>
where
    F: FnMut(i32, u32) -> (String, String, bool),
{
    let mut per_pid = std::collections::HashMap::<i32, usize>::new();
    let mut out = Vec::new();
    for row in rows {
        if out.len() >= MAX_LISTED_WINDOWS {
            break;
        }
        let (app_name, bundle_id, minimized) = lookup_app(row.pid, row.window_id);
        let clean_app = sanitize_ax_text(&app_name, MAX_AX_APP_NAME_CHARS);
        let name = if clean_app.is_empty() {
            sanitize_ax_text(&row.title, MAX_AX_APP_NAME_CHARS)
        } else {
            clean_app
        };
        if is_own_process(row.pid, &name, self_pid, self_names) || is_system_chrome(&name) {
            continue;
        }
        let idx = per_pid.entry(row.pid).or_insert(0);
        let ax_index = *idx;
        *idx += 1;
        out.push(WindowInfo {
            app_name: name,
            title: row.title.clone(),
            pid: row.pid,
            bundle_id: sanitize_ax_text(&bundle_id, MAX_AX_BUNDLE_ID_CHARS),
            window_id: row.window_id,
            ax_index,
            minimized,
        });
    }
    out
}

pub(crate) fn parse_xprop_workarea(stdout: &str) -> Option<AxRect> {
    let (_, rhs) = stdout.split_once('=')?;
    let mut nums = rhs
        .split(',')
        .filter_map(|tok| tok.trim().parse::<f64>().ok().filter(|v| v.is_finite()));
    let (x, y, width, height) = (nums.next()?, nums.next()?, nums.next()?, nums.next()?);
    (width > 0.0 && height > 0.0).then_some(AxRect {
        x,
        y,
        width,
        height,
    })
}

pub(crate) fn parse_xrandr_monitors(stdout: &str, workarea: Option<AxRect>) -> Vec<DisplayInfo> {
    let mut raw = Vec::<(u32, bool, AxRect)>::new();
    for line in stdout.lines().filter(|l| l.contains(" connected")) {
        if raw.len() >= MAX_DISPLAYS {
            break;
        }
        let primary = line.contains(" primary ");
        let Some(rect) = line
            .split_whitespace()
            .find(|tok| tok.contains('x') && tok.contains('+'))
            .and_then(parse_xrandr_geometry_token)
        else {
            continue;
        };
        raw.push((raw.len() as u32 + 1, primary, rect));
    }
    if !raw.iter().any(|(_, p, _)| *p)
        && let Some(first) = raw.first_mut()
    {
        first.1 = true;
    }
    let primary_h = raw
        .iter()
        .find(|(_, p, _)| *p)
        .map(|(_, _, r)| r.height)
        .unwrap_or(0.0);
    if primary_h <= 0.0 {
        return Vec::new();
    }
    raw.into_iter()
        .map(|(id, primary, mon)| {
            let vis = if primary {
                workarea
                    .and_then(|wa| intersect_rects(mon, wa))
                    .unwrap_or(mon)
            } else {
                mon
            };
            let to_screen = |r: AxRect| ScreenRect {
                x: r.x,
                y: primary_h - (r.y + r.height),
                width: r.width,
                height: r.height,
            };
            DisplayInfo {
                id,
                primary,
                scale: 1.0,
                frame: to_screen(mon),
                visible_frame: to_screen(vis),
                visible_ax: vis,
            }
        })
        .collect()
}

fn parse_xrandr_geometry_token(token: &str) -> Option<AxRect> {
    let (wh, xy) = token.split_once('+')?;
    let (w_str, h_str) = wh.split_once('x')?;
    let (x_str, y_str) = xy.split_once('+')?;
    let width: f64 = w_str
        .split('/')
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())?;
    let height: f64 = h_str
        .split('/')
        .next()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())?;
    (width > 0.0 && height > 0.0).then_some(AxRect {
        x: x_str.parse::<f64>().ok().filter(|v| v.is_finite())?,
        y: y_str.parse::<f64>().ok().filter(|v| v.is_finite())?,
        width,
        height,
    })
}

fn intersect_rects(a: AxRect, b: AxRect) -> Option<AxRect> {
    let (left, top) = (a.x.max(b.x), a.y.max(b.y));
    let (right, bottom) = (
        (a.x + a.width).min(b.x + b.width),
        (a.y + a.height).min(b.y + b.height),
    );
    (right > left && bottom > top).then_some(AxRect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

pub(crate) fn parse_xdotool_shell_geometry(stdout: &str) -> Option<AxRect> {
    let (mut x, mut y, mut w, mut h) = (None, None, None, None);
    for line in stdout.lines() {
        if let Some((k, v)) = line.trim().split_once('=')
            && let Ok(val) = v.trim().parse::<f64>()
            && val.is_finite()
        {
            match k.trim() {
                "X" => x = Some(val),
                "Y" => y = Some(val),
                "WIDTH" => w = Some(val),
                "HEIGHT" => h = Some(val),
                _ => {}
            }
        }
    }
    let (width, height) = (w?, h?);
    (width > 0.0 && height > 0.0).then_some(AxRect {
        x: x?,
        y: y?,
        width,
        height,
    })
}

fn clamp_x11_i32(value: f64) -> i32 {
    if value.is_finite() {
        value.round().clamp(-1_000_000.0, 1_000_000.0) as i32
    } else {
        0
    }
}

pub(crate) fn format_wmctrl_move_resize_arg(rect: AxRect) -> String {
    format!(
        "0,{},{},{},{}",
        clamp_x11_i32(rect.x),
        clamp_x11_i32(rect.y),
        clamp_x11_i32(rect.width).max(1),
        clamp_x11_i32(rect.height).max(1)
    )
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn is_valid_x11_decimal_id(raw: &str) -> bool {
    !raw.is_empty() && raw.len() <= 10 && raw != "0" && raw.bytes().all(|b| b.is_ascii_digit())
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn xdotool_move_resize_args(xid_dec: &str, rect: AxRect) -> ([String; 5], [String; 5]) {
    let x = clamp_x11_i32(rect.x).to_string();
    let y = clamp_x11_i32(rect.y).to_string();
    let w = clamp_x11_i32(rect.width).max(1).to_string();
    let h = clamp_x11_i32(rect.height).max(1).to_string();
    (
        ["windowsize".into(), "--".into(), xid_dec.into(), w, h],
        ["windowmove".into(), "--".into(), xid_dec.into(), x, y],
    )
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_xprop_window_props(props: &str) -> (Option<String>, bool) {
    let minimized = props.contains("_NET_WM_STATE_HIDDEN");
    let wm_class = props
        .lines()
        .find(|l| l.trim_start().starts_with("WM_CLASS"))
        .and_then(last_quoted_xprop_token)
        .map(|s| {
            sanitize_ax_text(
                s.trim().trim_end_matches(".desktop"),
                MAX_AX_BUNDLE_ID_CHARS,
            )
        })
        .filter(|s| !s.is_empty());
    (wm_class, minimized)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn last_quoted_xprop_token(line: &str) -> Option<String> {
    let mut last = None;
    let mut chars = line.chars();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut token = String::new();
        while let Some(inner) = chars.next() {
            if inner == '\\' {
                if let Some(esc) = chars.next() {
                    token.push(esc);
                }
            } else if inner == '"' {
                last = Some(token);
                break;
            } else {
                token.push(inner);
            }
        }
    }
    last
}
