use crate::context_rank::{SummonContext, is_text_input_role};

const SW_RESTORE: i32 = 9;
const GUI_CARETBLINKING: u32 = 1;

#[allow(dead_code)]
#[repr(C)]
struct GuiThreadInfo {
    cb_size: u32,
    flags: u32,
    hwnd_active: isize,
    hwnd_focus: isize,
    hwnd_capture: isize,
    hwnd_menu_owner: isize,
    hwnd_move_size: isize,
    hwnd_caret: isize,
    rc_caret: [i32; 4],
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(crate) fn GetForegroundWindow() -> isize;
    pub(crate) fn SetForegroundWindow(hwnd: isize) -> i32;
    pub(crate) fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
    pub(crate) fn IsWindow(hwnd: isize) -> i32;
    pub(crate) fn IsWindowVisible(hwnd: isize) -> i32;
    pub(crate) fn IsIconic(hwnd: isize) -> i32;
    pub(crate) fn BringWindowToTop(hwnd: isize) -> i32;
    pub(crate) fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
    pub(crate) fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
    pub(crate) fn EnumWindows(
        cb: unsafe extern "system" fn(isize, isize) -> i32,
        lparam: isize,
    ) -> i32;
    fn GetGUIThreadInfo(id_thread: u32, info: *mut GuiThreadInfo) -> i32;
    pub(crate) fn GetClassNameW(hwnd: isize, class_name: *mut u16, max_count: i32) -> i32;
    pub(crate) fn GetWindowTextW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

pub(crate) fn restore_windows_focus(window_handle: u64, pid: Option<i32>) -> bool {
    let hwnd = resolve_target_hwnd(window_handle, pid);
    if hwnd == 0 {
        return false;
    }
    unsafe {
        if IsIconic(hwnd) != 0 {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(hwnd) != 0 {
            return true;
        }
        let fg = GetForegroundWindow();
        let fg_tid = if fg != 0 {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
        let _ = BringWindowToTop(hwnd);
        let ok = SetForegroundWindow(hwnd) != 0;
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, 0);
        }
        ok
    }
}

fn resolve_target_hwnd(window_handle: u64, pid: Option<i32>) -> isize {
    if window_handle != 0 && unsafe { IsWindow(window_handle as isize) } != 0 {
        return window_handle as isize;
    }
    let Some(target_pid) = pid.and_then(|v| u32::try_from(v).ok()) else {
        return 0;
    };
    unsafe extern "system" fn visit(hwnd: isize, lparam: isize) -> i32 {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if lparam == 0 {
                return 0;
            }
            let slot = unsafe { &mut *(lparam as *mut (u32, isize)) };
            let mut owner = 0u32;
            unsafe {
                let _ = GetWindowThreadProcessId(hwnd, &raw mut owner);
                if owner == slot.0 && (IsWindowVisible(hwnd) != 0 || IsIconic(hwnd) != 0) {
                    slot.1 = hwnd;
                    return 0;
                }
            }
            1
        }))
        .unwrap_or(0)
    }
    let mut slot = (target_pid, 0isize);
    unsafe {
        let _ = EnumWindows(visit, (&raw mut slot) as isize);
    }
    slot.1
}

pub(crate) fn external_foreground_window() -> isize {
    let fg = unsafe { GetForegroundWindow() };
    if fg == 0 {
        return 0;
    }
    let mut fg_pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
    }
    if fg_pid == std::process::id() { 0 } else { fg }
}

pub(crate) fn query_windows_focus(pre_summon_hwnd: Option<isize>) -> SummonContext {
    unsafe {
        let fg = pre_summon_hwnd
            .filter(|hwnd| *hwnd != 0)
            .unwrap_or_else(external_foreground_window);
        if fg == 0 {
            return SummonContext::default();
        }
        let tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
        let mut info: GuiThreadInfo = std::mem::zeroed();
        info.cb_size = std::mem::size_of::<GuiThreadInfo>() as u32;
        let mut in_text = false;
        if tid != 0 && GetGUIThreadInfo(tid, &raw mut info) != 0 {
            in_text = (info.flags & GUI_CARETBLINKING) != 0 || info.hwnd_caret != 0;
            let target = if info.hwnd_focus != 0 {
                info.hwnd_focus
            } else {
                fg
            };
            if let Some(class) = window_class_name(target) {
                in_text = in_text || is_text_input_role(&class);
            }
        }
        SummonContext {
            focused_in_text_input: in_text,
            ..SummonContext::default()
        }
    }
}

pub(crate) fn window_class_name(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]))
}

pub(crate) fn window_title_for_pid(pid: i32) -> Option<String> {
    let target = u32::try_from(pid).ok().filter(|v| *v > 0)?;
    let (captured_hwnd, captured_pid, _, captured_title) = SummonContext::last_focus_target();
    if captured_pid == Some(pid) {
        if let Some(title) = captured_title {
            return Some(title);
        }
        if let Some(title) = read_hwnd_title(captured_hwnd as isize) {
            return Some(title);
        }
    }
    let fg = external_foreground_window();
    if fg != 0 {
        let mut fg_pid = 0u32;
        unsafe {
            let _ = GetWindowThreadProcessId(fg, &raw mut fg_pid);
        }
        if fg_pid == target
            && let Some(title) = read_hwnd_title(fg)
        {
            return Some(title);
        }
    }
    let hwnd = resolve_target_hwnd(0, Some(pid));
    read_hwnd_title(hwnd)
}

fn read_hwnd_title(hwnd: isize) -> Option<String> {
    if hwnd == 0 {
        return None;
    }
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
    let trimmed = title.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}
