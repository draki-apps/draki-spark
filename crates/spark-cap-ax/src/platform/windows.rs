#[cfg(target_os = "windows")]
use spark_plugin_sdk::macos_ax::AxCallError;

#[cfg(test)]
pub(crate) use super::windows_geom::{
    WS_CHILD, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
pub(crate) use super::windows_geom::{
    WinRect, compensate_dwm_frame, display_info_from_monitor, exe_stem, is_win32_shell_class,
    should_list_win32_window, visible_ax_from_win_rects,
};
#[cfg(target_os = "windows")]
use crate::WindowInfo;
#[cfg(target_os = "windows")]
use crate::types::{AxRect, DisplayInfo};

#[cfg(target_os = "windows")]
mod win32_impl {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use super::super::own_exe_stem;
    use super::super::windows_ffi::*;
    use super::*;
    use crate::sanitize::{
        MAX_AX_APP_NAME_CHARS, MAX_AX_TITLE_CHARS, MAX_DISPLAYS, MAX_LISTED_WINDOWS,
        safe_exe_filename, sanitize_ax_text,
    };
    use crate::windows::filter::{is_decoration_title, is_own_process, is_system_chrome};

    const MAX_ENUM_HWNDS: usize = 4_096;
    const WIN32_ENUM_BUDGET: Duration = Duration::from_millis(450);

    struct RawEntry {
        hwnd: isize,
        info: WindowInfo,
    }

    struct EnumState {
        entries: Vec<RawEntry>,
        exe_cache: HashMap<u32, String>,
        visited: usize,
        deadline: Instant,
    }

    fn collect_entries() -> Vec<RawEntry> {
        unsafe extern "system" fn visit(hwnd: isize, lparam: isize) -> i32 {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if lparam == 0 {
                    return 0;
                }
                let state = unsafe { &mut *(lparam as *mut EnumState) };
                state.visited = state.visited.saturating_add(1);
                if state.entries.len() >= MAX_LISTED_WINDOWS
                    || state.visited > MAX_ENUM_HWNDS
                    || Instant::now() >= state.deadline
                {
                    return 0;
                }
                if let Some(entry) = unsafe { inspect_hwnd(hwnd, &mut state.exe_cache) } {
                    state.entries.push(entry);
                }
                1
            }))
            .unwrap_or(0)
        }
        let mut state = EnumState {
            entries: Vec::new(),
            exe_cache: HashMap::new(),
            visited: 0,
            deadline: Instant::now() + WIN32_ENUM_BUDGET,
        };
        unsafe {
            let _ = EnumWindows(visit, (&raw mut state) as isize);
        }
        let self_pid = std::process::id();
        let own = own_exe_stem();
        let own_refs: &[&str] = if own.is_empty() { &[] } else { &[own] };
        let mut per_pid = HashMap::<i32, usize>::new();
        state
            .entries
            .into_iter()
            .filter(|e| {
                !is_own_process(e.info.pid, &e.info.app_name, self_pid, own_refs)
                    && !is_system_chrome(&e.info.app_name)
            })
            .take(MAX_LISTED_WINDOWS)
            .map(|mut e| {
                let idx = per_pid.entry(e.info.pid).or_insert(0);
                e.info.ax_index = *idx;
                *idx += 1;
                e
            })
            .collect()
    }

    unsafe fn inspect_hwnd(hwnd: isize, exe_cache: &mut HashMap<u32, String>) -> Option<RawEntry> {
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
        if unsafe { IsHungAppWindow(hwnd) != 0 } {
            return None;
        }
        let title = sanitize_ax_text(
            &read_wstr(|b, n| unsafe { GetWindowTextW(hwnd, b, n) }),
            MAX_AX_TITLE_CHARS,
        );
        if is_decoration_title(&title) {
            return None;
        }
        let mut raw_pid = 0u32;
        let _ = unsafe { GetWindowThreadProcessId(hwnd, &raw mut raw_pid) };
        let pid = i32::try_from(raw_pid).ok().filter(|p| *p > 0)?;
        let bundle_id = exe_cache
            .entry(raw_pid)
            .or_insert_with(|| {
                query_exe_path(raw_pid)
                    .map(|p| safe_exe_filename(&p))
                    .unwrap_or_default()
            })
            .clone();
        let app_name = exe_stem(&bundle_id)
            .map(|s| sanitize_ax_text(&s, MAX_AX_APP_NAME_CHARS))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| sanitize_ax_text(&title, MAX_AX_APP_NAME_CHARS));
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
                if list.len() >= MAX_DISPLAYS {
                    return 0;
                }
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
        if fg != 0 && unsafe { IsHungAppWindow(fg) == 0 } {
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
