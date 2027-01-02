#[cfg(target_os = "linux")]
use spark_plugin_sdk::macos_ax::AxCallError;

pub(crate) use super::linux_x11_parse::{
    format_wmctrl_move_resize_arg, is_valid_x11_decimal_id, parse_wmctrl_lpg,
    parse_xdotool_shell_geometry, parse_xprop_window_props, parse_xprop_workarea,
    parse_xrandr_monitors, rows_to_window_infos, xdotool_move_resize_args,
};
#[cfg(target_os = "linux")]
use super::{own_exe_name, run_linux_cmd};
#[cfg(target_os = "linux")]
use crate::WindowInfo;
#[cfg(target_os = "linux")]
use crate::types::{AxRect, DisplayInfo};

#[cfg(target_os = "linux")]
pub(crate) fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    let out = run_linux_cmd("wmctrl", &["-lpG"])
        .ok_or_else(|| AxCallError::Failed("wmctrl is not available on X11".into()))?;
    let rows = parse_wmctrl_lpg(&out);
    let self_pid = std::process::id();
    let own = own_exe_name();
    let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own] };
    let mut proc_cache = std::collections::HashMap::<i32, (String, String)>::new();
    Ok(rows_to_window_infos(
        &rows,
        self_pid,
        own_refs,
        |pid, xid| {
            let (comm, exe) = proc_cache
                .entry(pid)
                .or_insert_with(|| read_proc_identity(pid));
            inspect_xprop_with_identity(comm, exe, xid)
        },
    ))
}

#[cfg(target_os = "linux")]
fn read_proc_identity(pid: i32) -> (String, String) {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .ok()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    (comm, exe)
}

#[cfg(target_os = "linux")]
fn inspect_xprop_with_identity(comm: &str, exe: &str, xid: u32) -> (String, String, bool) {
    let hex = format!("0x{xid:08x}");
    let props = run_linux_cmd(
        "xprop",
        &["-id", &hex, "-notype", "WM_CLASS", "_NET_WM_STATE"],
    )
    .unwrap_or_default();
    let (wm_class, minimized) = parse_xprop_window_props(&props);
    let app_name = wm_class.clone().unwrap_or_else(|| comm.to_owned());
    let bundle_id = wm_class.unwrap_or_else(|| {
        if exe.is_empty() {
            comm.to_owned()
        } else {
            exe.to_owned()
        }
    });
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
    if pid <= 0 && window_id == 0 {
        return Err(AxCallError::Failed("invalid window target".into()));
    }
    let target_xid = if window_id != 0 {
        Some(window_id)
    } else {
        resolve_xid_for_pid(pid, title_hint)
    }
    .ok_or_else(|| AxCallError::Failed("that window is no longer open".into()))?;
    let hex = format!("0x{target_xid:08x}");
    let dec = target_xid.to_string();
    if run_linux_cmd("wmctrl", &["-i", "-a", &hex]).is_some()
        || run_linux_cmd("xdotool", &["windowactivate", "--", &dec]).is_some()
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
    if pid <= 0 {
        return None;
    }
    let rows = parse_wmctrl_lpg(&run_linux_cmd("wmctrl", &["-lpG"])?);
    let wanted = title_hint.trim();
    rows.iter()
        .find(|r| r.pid == pid && !wanted.is_empty() && r.title == wanted)
        .or_else(|| rows.iter().find(|r| r.pid == pid))
        .map(|r| r.window_id)
}

#[cfg(target_os = "linux")]
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid application".into()));
    }
    if let Some(out) = run_linux_cmd("wmctrl", &["-lpG"])
        && let Some(row) = parse_wmctrl_lpg(&out).into_iter().find(|r| r.pid == pid)
    {
        return Ok(row.rect);
    }
    let pid_arg = pid.to_string();
    let search = run_linux_cmd("xdotool", &["search", "--onlyvisible", "--pid", &pid_arg])
        .ok_or_else(|| AxCallError::Failed("couldn't find an X11 window for that app".into()))?;
    let xid = search
        .lines()
        .map(str::trim)
        .find(|s| is_valid_x11_decimal_id(s))
        .ok_or_else(|| AxCallError::Failed("couldn't find an X11 window for that app".into()))?;
    let geom = run_linux_cmd("xdotool", &["getwindowgeometry", "--shell", "--", xid])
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
        let (sz, mv_args) = xdotool_move_resize_args(&dec, rect);
        let sz_refs: [&str; 5] = std::array::from_fn(|i| sz[i].as_str());
        let mv_refs: [&str; 5] = std::array::from_fn(|i| mv_args[i].as_str());
        if run_linux_cmd("xdotool", &sz_refs).is_some()
            && run_linux_cmd("xdotool", &mv_refs).is_some()
        {
            return Ok(());
        }
    }
    Err(AxCallError::Failed("couldn't move X11 window".into()))
}
