#[cfg(target_os = "windows")]
use spark_plugin_sdk::macos_ax::AxCallError;

#[cfg(target_os = "windows")]
use crate::WindowInfo;
use crate::types::{AxRect, DisplayInfo, ScreenRect};

pub(crate) const WS_CHILD: u32 = 0x4000_0000;
pub(crate) const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub(crate) const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub(crate) const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WinRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WinRect {
    pub(crate) const fn width(self) -> i32 {
        self.right - self.left
    }

    pub(crate) const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub(crate) const fn is_non_empty(self) -> bool {
        self.right > self.left && self.bottom > self.top
    }
}

pub(crate) fn should_list_win32_window(
    visible: bool,
    cloaked: u32,
    style: u32,
    ex_style: u32,
    has_owner: bool,
) -> bool {
    if !visible || cloaked != 0 || (style & WS_CHILD) != 0 {
        return false;
    }
    if (ex_style & WS_EX_APPWINDOW) != 0 {
        return true;
    }
    (ex_style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)) == 0 && !has_owner
}

pub(crate) fn is_win32_shell_class(class_name: &str) -> bool {
    matches!(
        class_name.trim(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
    )
}

/// Compensates `target` (visible screen frame) for Windows 10/11 DWM invisible resize borders
/// (`DWMWA_EXTENDED_FRAME_BOUNDS` vs `GetWindowRect`) so tiled windows sit flush without gaps.
pub(crate) fn compensate_dwm_frame(
    target: AxRect,
    outer: WinRect,
    extended: Option<WinRect>,
) -> WinRect {
    let tx = target.x.round() as i32;
    let ty = target.y.round() as i32;
    let tw = (target.width.round() as i32).max(1);
    let th = (target.height.round() as i32).max(1);
    let Some(ext) = extended.filter(|r| r.is_non_empty() && outer.is_non_empty()) else {
        return WinRect {
            left: tx,
            top: ty,
            right: tx + tw,
            bottom: ty + th,
        };
    };
    let pad_left = (ext.left - outer.left).clamp(-64, 64);
    let pad_top = (ext.top - outer.top).clamp(-64, 64);
    let pad_right = (outer.right - ext.right).clamp(-64, 64);
    let pad_bottom = (outer.bottom - ext.bottom).clamp(-64, 64);
    let out_w = (tw + pad_left + pad_right).max(1);
    let out_h = (th + pad_top + pad_bottom).max(1);
    let left = tx - pad_left;
    let top = ty - pad_top;
    WinRect {
        left,
        top,
        right: left + out_w,
        bottom: top + out_h,
    }
}

pub(crate) fn visible_ax_from_win_rects(
    outer: WinRect,
    extended: Option<WinRect>,
) -> Option<AxRect> {
    let chosen = extended
        .filter(|r| r.is_non_empty())
        .or_else(|| outer.is_non_empty().then_some(outer))?;
    Some(AxRect {
        x: f64::from(chosen.left),
        y: f64::from(chosen.top),
        width: f64::from(chosen.width()),
        height: f64::from(chosen.height()),
    })
}

pub(crate) fn display_info_from_monitor(
    id: u32,
    monitor: WinRect,
    work: WinRect,
    primary: bool,
    primary_height: f64,
) -> Option<DisplayInfo> {
    if !monitor.is_non_empty() || !work.is_non_empty() || primary_height <= 0.0 {
        return None;
    }
    let to_screen = |r: WinRect| ScreenRect {
        x: f64::from(r.left),
        y: primary_height - f64::from(r.bottom),
        width: f64::from(r.width()),
        height: f64::from(r.height()),
    };
    Some(DisplayInfo {
        id,
        primary,
        scale: 1.0,
        frame: to_screen(monitor),
        visible_frame: to_screen(work),
        visible_ax: AxRect {
            x: f64::from(work.left),
            y: f64::from(work.top),
            width: f64::from(work.width()),
            height: f64::from(work.height()),
        },
    })
}

#[cfg(target_os = "windows")]
mod win32_impl {
    use super::super::windows_ffi::*;
    use super::*;
    use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

    struct RawEntry {
        hwnd: isize,
        info: WindowInfo,
    }

    fn collect_entries() -> Vec<RawEntry> {
        unsafe extern "system" fn visit(hwnd: isize, lparam: isize) -> i32 {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if lparam == 0 {
                    return 0;
                }
                let out = unsafe { &mut *(lparam as *mut Vec<RawEntry>) };
                if let Some(entry) = unsafe { inspect_hwnd(hwnd) } {
                    out.push(entry);
                }
                1
            }))
            .unwrap_or(0)
        }
        let mut raw = Vec::<RawEntry>::new();
        unsafe {
            let _ = EnumWindows(visit, (&raw mut raw) as isize);
        }
        let self_pid = std::process::id();
        let own = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own.as_str()] };
        let mut per_pid = std::collections::HashMap::<i32, usize>::new();
        raw.into_iter()
            .filter(|e| {
                !is_own_process(e.info.pid, &e.info.app_name, self_pid, own_refs)
                    && !is_system_chrome(&e.info.app_name)
            })
            .map(|mut e| {
                let idx = per_pid.entry(e.info.pid).or_insert(0);
                e.info.ax_index = *idx;
                *idx += 1;
                e
            })
            .collect()
    }

    unsafe fn inspect_hwnd(hwnd: isize) -> Option<RawEntry> {
        let visible = unsafe { IsWindowVisible(hwnd) != 0 };
        let mut cloaked = 0u32;
        let _ = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 };
        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
        let has_owner = unsafe { GetWindow(hwnd, GW_OWNER) != 0 };
        if !should_list_win32_window(visible, cloaked, style, ex_style, has_owner) {
            return None;
        }
        if is_win32_shell_class(&read_wstr(|b, n| unsafe { GetClassNameW(hwnd, b, n) })) {
            return None;
        }
        let title = read_wstr(|b, n| unsafe { GetWindowTextW(hwnd, b, n) });
        if is_decoration_title(&title) {
            return None;
        }
        let mut raw_pid = 0u32;
        let _ = unsafe { GetWindowThreadProcessId(hwnd, &raw mut raw_pid) };
        let pid = i32::try_from(raw_pid).ok().filter(|p| *p > 0)?;
        let bundle_id = query_exe_path(raw_pid).unwrap_or_default();
        let app_name = exe_stem(&bundle_id).unwrap_or_else(|| title.clone());
        Some(RawEntry {
            hwnd,
            info: WindowInfo {
                app_name,
                title,
                pid,
                bundle_id,
                window_id: hwnd as usize as u32,
                ax_index: 0,
                minimized: unsafe { IsIconic(hwnd) != 0 },
            },
        })
    }

    pub(super) fn list_windows_live() -> Result<Vec<WindowInfo>, AxCallError> {
        Ok(collect_entries().into_iter().map(|e| e.info).collect())
    }

    pub(super) fn list_screens_live() -> Result<Vec<DisplayInfo>, AxCallError> {
        unsafe extern "system" fn visit_mon(
            hmon: isize,
            _hdc: isize,
            _rect: *mut WinRect,
            data: isize,
        ) -> i32 {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if data == 0 {
                    return 0;
                }
                let list = unsafe { &mut *(data as *mut Vec<(u32, MonitorInfo)>) };
                let mut info: MonitorInfo = unsafe { std::mem::zeroed() };
                info.cb_size = std::mem::size_of::<MonitorInfo>() as u32;
                if unsafe { GetMonitorInfoW(hmon, &raw mut info) } != 0 {
                    list.push(((hmon as usize as u32).max(list.len() as u32 + 1), info));
                }
                1
            }))
            .unwrap_or(0)
        }
        let mut raw = Vec::<(u32, MonitorInfo)>::new();
        unsafe {
            let _ = EnumDisplayMonitors(0, std::ptr::null(), visit_mon, (&raw mut raw) as isize);
        }
        let primary_h = raw
            .iter()
            .find(|(_, m)| (m.dw_flags & MONITORINFOF_PRIMARY) != 0)
            .or_else(|| raw.first())
            .map(|(_, m)| f64::from(m.rc_monitor.height()))
            .unwrap_or(0.0);
        Ok(raw
            .into_iter()
            .filter_map(|(id, m)| {
                display_info_from_monitor(
                    id,
                    m.rc_monitor,
                    m.rc_work,
                    (m.dw_flags & MONITORINFOF_PRIMARY) != 0,
                    primary_h,
                )
            })
            .collect())
    }

    pub(super) fn focus_window_live(
        pid: i32,
        title_hint: &str,
        window_id: u32,
    ) -> Result<String, AxCallError> {
        let entries = collect_entries();
        let wanted = title_hint.trim();
        let chosen = entries
            .iter()
            .find(|e| window_id != 0 && e.info.window_id == window_id)
            .or_else(|| {
                entries
                    .iter()
                    .find(|e| e.info.pid == pid && !wanted.is_empty() && e.info.title == wanted)
            })
            .or_else(|| entries.iter().find(|e| e.info.pid == pid))
            .ok_or_else(|| AxCallError::Failed("that window is no longer open".to_owned()))?;
        activate_hwnd_foreground(chosen.hwnd);
        Ok(if wanted.is_empty() {
            chosen.info.title.clone()
        } else {
            wanted.to_owned()
        })
    }

    fn resolve_front_hwnd(pid: i32) -> Result<isize, AxCallError> {
        let fg = unsafe { GetForegroundWindow() };
        if fg != 0 {
            let mut fg_pid = 0u32;
            unsafe {
                let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
            }
            if i32::try_from(fg_pid).ok() == Some(pid) {
                return Ok(fg);
            }
        }
        let entries = collect_entries();
        entries
            .iter()
            .find(|e| e.info.pid == pid && !e.info.minimized)
            .or_else(|| entries.iter().find(|e| e.info.pid == pid))
            .map(|e| e.hwnd)
            .ok_or_else(|| {
                AxCallError::Failed("couldn't find a window for that application".into())
            })
    }

    pub(super) fn front_frame_live(pid: i32) -> Result<AxRect, AxCallError> {
        let (outer, ext) = query_window_and_dwm_rects(resolve_front_hwnd(pid)?)?;
        visible_ax_from_win_rects(outer, ext)
            .ok_or_else(|| AxCallError::Failed("couldn't read the window frame".into()))
    }

    pub(super) fn set_front_frame_live(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
        let hwnd = resolve_front_hwnd(pid)?;
        unsafe {
            if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
        }
        let (outer, ext) = query_window_and_dwm_rects(hwnd)?;
        let comp = compensate_dwm_frame(rect, outer, ext);
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                0,
                comp.left,
                comp.top,
                comp.width(),
                comp.height(),
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        };
        if ok == 0 {
            Err(AxCallError::Failed("couldn't move the window".into()))
        } else {
            Ok(())
        }
    }
}

#[cfg(target_os = "windows")]
pub(crate) fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    win32_impl::list_windows_live()
}
#[cfg(target_os = "windows")]
pub(crate) fn list_screens() -> Result<Vec<DisplayInfo>, AxCallError> {
    win32_impl::list_screens_live()
}
#[cfg(target_os = "windows")]
pub(crate) fn focus_window(
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Result<String, AxCallError> {
    win32_impl::focus_window_live(pid, title_hint, window_id)
}
#[cfg(target_os = "windows")]
pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    win32_impl::front_frame_live(pid)
}
#[cfg(target_os = "windows")]
pub(crate) fn set_front_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    win32_impl::set_front_frame_live(pid, rect)
}
