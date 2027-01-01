#[cfg(target_os = "linux")]
use spark_plugin_sdk::macos_ax::AxCallError;

#[cfg(target_os = "linux")]
use super::run_linux_cmd;
use crate::WindowInfo;
use crate::types::{AxRect, DisplayInfo, ScreenRect};
use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct X11WindowRow {
    pub window_id: u32,
    pub pid: i32,
    pub rect: AxRect,
    pub title: String,
}

pub(crate) fn parse_wmctrl_lpg(stdout: &str) -> Vec<X11WindowRow> {
    stdout
        .lines()
        .filter_map(|line| {
            let mut p = line.split_whitespace();
            let (id_tok, desk, pid_tok) = (p.next()?, p.next()?, p.next()?);
            let (xt, yt, wt, ht, _host) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
            if desk == "-1" {
                return None;
            }
            let hex = id_tok
                .strip_prefix("0x")
                .or_else(|| id_tok.strip_prefix("0X"))?;
            let window_id = u32::from_str_radix(hex, 16).ok().filter(|v| *v != 0)?;
            let pid = pid_tok.parse::<i32>().ok().filter(|v| *v > 0)?;
            let (x, y, w, h) = (
                xt.parse::<f64>().ok()?,
                yt.parse::<f64>().ok()?,
                wt.parse::<f64>().ok()?,
                ht.parse::<f64>().ok()?,
            );
            let title = p.collect::<Vec<_>>().join(" ");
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
        let (app_name, bundle_id, minimized) = lookup_app(row.pid, row.window_id);
        let name = if app_name.trim().is_empty() {
            row.title.clone()
        } else {
            app_name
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
            bundle_id,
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
        .filter_map(|tok| tok.trim().parse::<f64>().ok());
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
    let width: f64 = w_str.split('/').next()?.parse().ok()?;
    let height: f64 = h_str.split('/').next()?.parse().ok()?;
    (width > 0.0 && height > 0.0).then_some(AxRect {
        x: x_str.parse().ok()?,
        y: y_str.parse().ok()?,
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

pub(crate) fn format_wmctrl_move_resize_arg(rect: AxRect) -> String {
    format!(
        "0,{},{},{},{}",
        rect.x.round() as i32,
        rect.y.round() as i32,
        (rect.width.round() as i32).max(1),
        (rect.height.round() as i32).max(1)
    )
}

#[cfg(target_os = "linux")]
pub(crate) fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    let out = run_linux_cmd("wmctrl", &["-lpG"])
        .ok_or_else(|| AxCallError::Failed("wmctrl is not available on X11".into()))?;
    let rows = parse_wmctrl_lpg(&out);
    let self_pid = std::process::id();
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own.as_str()] };
    Ok(rows_to_window_infos(
        &rows,
        self_pid,
        own_refs,
        inspect_proc_and_xprop,
    ))
}

#[cfg(target_os = "linux")]
fn inspect_proc_and_xprop(pid: i32, xid: u32) -> (String, String, bool) {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hex = format!("0x{xid:08x}");
    let props = run_linux_cmd(
        "xprop",
        &["-id", &hex, "-notype", "WM_CLASS", "_NET_WM_STATE"],
    )
    .unwrap_or_default();
    let minimized = props.contains("_NET_WM_STATE_HIDDEN");
    let wm_class = props
        .lines()
        .find(|l| l.trim_start().starts_with("WM_CLASS"))
        .and_then(|l| l.rsplit('"').nth(1))
        .map(|s| s.trim().trim_end_matches(".desktop").to_owned())
        .filter(|s| !s.is_empty());
    let app_name = wm_class.clone().unwrap_or_else(|| comm.clone());
    let bundle_id = wm_class.unwrap_or(if exe.is_empty() { comm } else { exe });
    (app_name, bundle_id, minimized)
}

#[cfg(target_os = "linux")]
pub(crate) fn list_screens() -> Result<Vec<DisplayInfo>, AxCallError> {
    let xrandr = run_linux_cmd("xrandr", &["--query"])
        .ok_or_else(|| AxCallError::Failed("xrandr is not available".into()))?;
    let workarea = run_linux_cmd("xprop", &["-root", "-notype", "_NET_WORKAREA"])
        .as_deref()
        .and_then(parse_xprop_workarea);
    Ok(parse_xrandr_monitors(&xrandr, workarea))
}

#[cfg(target_os = "linux")]
pub(crate) fn focus_window(
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Result<String, AxCallError> {
    let target_xid = if window_id != 0 {
        Some(window_id)
    } else {
        resolve_xid_for_pid(pid, title_hint)
    }
    .ok_or_else(|| AxCallError::Failed("that window is no longer open".into()))?;
    let hex = format!("0x{target_xid:08x}");
    let dec = target_xid.to_string();
    if run_linux_cmd("wmctrl", &["-i", "-a", &hex]).is_some()
        || run_linux_cmd("xdotool", &["windowactivate", &dec]).is_some()
    {
        Ok(if title_hint.trim().is_empty() {
            "window".into()
        } else {
            title_hint.trim().to_owned()
        })
    } else {
        Err(AxCallError::Failed("couldn't focus X11 window".into()))
    }
}

#[cfg(target_os = "linux")]
fn resolve_xid_for_pid(pid: i32, title_hint: &str) -> Option<u32> {
    let rows = parse_wmctrl_lpg(&run_linux_cmd("wmctrl", &["-lpG"])?);
    let wanted = title_hint.trim();
    rows.iter()
        .find(|r| r.pid == pid && !wanted.is_empty() && r.title == wanted)
        .or_else(|| rows.iter().find(|r| r.pid == pid))
        .map(|r| r.window_id)
}

#[cfg(target_os = "linux")]
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    if let Some(out) = run_linux_cmd("wmctrl", &["-lpG"])
        && let Some(row) = parse_wmctrl_lpg(&out).into_iter().find(|r| r.pid == pid)
    {
        return Ok(row.rect);
    }
    let search = run_linux_cmd(
        "xdotool",
        &["search", "--onlyvisible", "--pid", &pid.to_string()],
    )
    .ok_or_else(|| AxCallError::Failed("couldn't find an X11 window for that app".into()))?;
    let xid = search
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AxCallError::Failed("couldn't find an X11 window for that app".into()))?;
    let geom = run_linux_cmd("xdotool", &["getwindowgeometry", "--shell", xid])
        .ok_or_else(|| AxCallError::Failed("couldn't read X11 window geometry".into()))?;
    parse_xdotool_shell_geometry(&geom)
        .ok_or_else(|| AxCallError::Failed("couldn't parse X11 window geometry".into()))
}

#[cfg(target_os = "linux")]
pub(crate) fn set_front_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    if let Some(xid) = resolve_xid_for_pid(pid, "") {
        let hex = format!("0x{xid:08x}");
        let _ = run_linux_cmd(
            "wmctrl",
            &[
                "-i",
                "-r",
                &hex,
                "-b",
                "remove,maximized_vert,maximized_horz,fullscreen",
            ],
        );
        let mv = format_wmctrl_move_resize_arg(rect);
        if run_linux_cmd("wmctrl", &["-i", "-r", &hex, "-e", &mv]).is_some() {
            return Ok(());
        }
        let dec = xid.to_string();
        let (x, y, w, h) = (
            (rect.x.round() as i32).to_string(),
            (rect.y.round() as i32).to_string(),
            (rect.width.round() as i32).max(1).to_string(),
            (rect.height.round() as i32).max(1).to_string(),
        );
        if run_linux_cmd("xdotool", &["windowsize", &dec, &w, &h]).is_some()
            && run_linux_cmd("xdotool", &["windowmove", &dec, &x, &y]).is_some()
        {
            return Ok(());
        }
    }
    Err(AxCallError::Failed("couldn't move X11 window".into()))
}
