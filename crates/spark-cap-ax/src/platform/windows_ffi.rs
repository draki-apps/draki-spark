use spark_plugin_sdk::macos_ax::AxCallError;

use super::windows::WinRect;

pub(super) const GWL_STYLE: i32 = -16;
pub(super) const GWL_EXSTYLE: i32 = -20;
pub(super) const GW_OWNER: u32 = 4;
pub(super) const SW_SHOW: i32 = 5;
pub(super) const SW_RESTORE: i32 = 9;
pub(super) const SWP_NOZORDER: u32 = 0x0004;
pub(super) const SWP_NOACTIVATE: u32 = 0x0010;
pub(super) const SWP_FRAMECHANGED: u32 = 0x0020;
pub(super) const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
pub(super) const DWMWA_CLOAKED: u32 = 14;
pub(super) const MONITORINFOF_PRIMARY: u32 = 1;
pub(super) const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
pub(super) struct MonitorInfo {
    pub cb_size: u32,
    pub rc_monitor: WinRect,
    pub rc_work: WinRect,
    pub dw_flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn EnumWindows(
        cb: unsafe extern "system" fn(isize, isize) -> i32,
        lparam: isize,
    ) -> i32;
    pub(super) fn EnumDisplayMonitors(
        hdc: isize,
        clip: *const WinRect,
        cb: unsafe extern "system" fn(isize, isize, *mut WinRect, isize) -> i32,
        data: isize,
    ) -> i32;
    pub(super) fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    pub(super) fn IsWindowVisible(hwnd: isize) -> i32;
    pub(super) fn IsIconic(hwnd: isize) -> i32;
    pub(super) fn IsZoomed(hwnd: isize) -> i32;
    pub(super) fn GetWindow(hwnd: isize, cmd: u32) -> isize;
    pub(super) fn GetWindowLongW(hwnd: isize, index: i32) -> i32;
    pub(super) fn GetWindowTextW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
    pub(super) fn GetClassNameW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
    pub(super) fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    pub(super) fn GetForegroundWindow() -> isize;
    pub(super) fn SetForegroundWindow(hwnd: isize) -> i32;
    pub(super) fn BringWindowToTop(hwnd: isize) -> i32;
    pub(super) fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
    pub(super) fn GetWindowRect(hwnd: isize, rect: *mut WinRect) -> i32;
    pub(super) fn SetWindowPos(
        hwnd: isize,
        after: isize,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    ) -> i32;
    pub(super) fn AttachThreadInput(attach: u32, to: u32, flag: i32) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    pub(super) fn DwmGetWindowAttribute(
        hwnd: isize,
        attribute: u32,
        value: *mut std::ffi::c_void,
        size: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    pub(super) fn QueryFullProcessImageNameW(
        proc_handle: isize,
        flags: u32,
        buf: *mut u16,
        size: *mut u32,
    ) -> i32;
    pub(super) fn CloseHandle(handle: isize) -> i32;
    pub(super) fn GetCurrentThreadId() -> u32;
}

pub(super) fn read_wstr(call: impl FnOnce(*mut u16, i32) -> i32) -> String {
    let mut buf = [0u16; 512];
    let len = call(buf.as_mut_ptr(), buf.len() as i32);
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
            .trim()
            .to_owned()
    }
}

pub(super) fn query_exe_path(pid: u32) -> Option<String> {
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h == 0 {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &raw mut len) };
    unsafe {
        let _ = CloseHandle(h);
    }
    (ok != 0 && len > 0).then(|| String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
}

pub(super) fn exe_stem(path: &str) -> Option<String> {
    let base = path.rsplit(['\\', '/']).find(|s| !s.is_empty())?;
    let stem = if base.len() > 4 && base[base.len() - 4..].eq_ignore_ascii_case(".exe") {
        &base[..base.len() - 4]
    } else {
        base
    };
    (!stem.trim().is_empty()).then(|| stem.trim().to_owned())
}

pub(super) fn activate_hwnd_foreground(hwnd: isize) {
    unsafe {
        let cmd = if IsIconic(hwnd) != 0 {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, cmd);
        if SetForegroundWindow(hwnd) == 0 {
            let fg = GetForegroundWindow();
            let fg_tid = (fg != 0)
                .then(|| GetWindowThreadProcessId(fg, std::ptr::null_mut()))
                .unwrap_or(0);
            let cur_tid = GetCurrentThreadId();
            let attached =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
    }
}

pub(super) fn query_window_and_dwm_rects(
    hwnd: isize,
) -> Result<(WinRect, Option<WinRect>), AxCallError> {
    let mut outer = WinRect::default();
    if unsafe { GetWindowRect(hwnd, &raw mut outer) } == 0 {
        return Err(AxCallError::Failed("couldn't read the window frame".into()));
    }
    let mut ext = WinRect::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut ext).cast(),
            std::mem::size_of::<WinRect>() as u32,
        )
    };
    Ok((outer, (hr == 0 && ext.is_non_empty()).then_some(ext)))
}
