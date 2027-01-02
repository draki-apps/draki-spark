use super::FrontmostApp;
use super::subproc::{has_control_chars, sanitize_window_text};

#[cfg(all(target_os = "windows", not(test)))]
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[cfg(all(target_os = "windows", not(test)))]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
    fn GetWindowTextW(hwnd: isize, text: *mut u16, max_count: i32) -> i32;
}

#[cfg(all(target_os = "windows", not(test)))]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
    fn QueryFullProcessImageNameW(
        process: isize,
        flags: u32,
        exe_name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

#[cfg(all(target_os = "windows", not(test)))]
struct ProcessHandle(isize);

#[cfg(all(target_os = "windows", not(test)))]
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        if self.0 == 0 {
            return;
        }
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(target_os = "windows")]
pub(in crate::window_focus) fn frontmost_app_with_handle()
-> Option<(FrontmostApp, u64, Option<String>)> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return None;
        }
        let mut raw_pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, &raw mut raw_pid);
        let pid = i32::try_from(raw_pid).ok().filter(|value| *value > 0)?;
        let exe_path = query_process_image_path(raw_pid);
        let title = read_window_title(hwnd);
        let app = frontmost_from_win32(pid, exe_path.as_deref(), title.as_deref())?;
        Some((app, hwnd as usize as u64, title))
    }
}

#[cfg(all(target_os = "windows", not(test)))]
unsafe fn query_process_image_path(pid: u32) -> Option<String> {
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw == 0 {
        return None;
    }
    let handle = ProcessHandle(raw);
    let mut buf = [0u16; 2048];
    let mut size = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle.0, 0, buf.as_mut_ptr(), &raw mut size) };
    if ok == 0 || size == 0 {
        return None;
    }
    let len = (size as usize).min(buf.len());
    let path = String::from_utf16_lossy(&buf[..len]);
    let trimmed = path.trim();
    (!trimmed.is_empty() && !has_control_chars(trimmed)).then(|| trimmed.to_owned())
}

#[cfg(all(target_os = "windows", not(test)))]
unsafe fn read_window_title(hwnd: isize) -> Option<String> {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
    sanitize_window_text(&title)
}

pub(in crate::window_focus) fn exe_display_name(exe_path: &str) -> Option<String> {
    let trimmed = exe_path.trim().trim_matches('"');
    if trimmed.is_empty() || has_control_chars(trimmed) {
        return None;
    }
    let base = trimmed
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())?
        .trim();
    if base.is_empty() {
        return None;
    }
    let stem = base
        .strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".EXE"))
        .or_else(|| {
            if base.len() > 4 && base[base.len() - 4..].eq_ignore_ascii_case(".exe") {
                Some(&base[..base.len() - 4])
            } else {
                None
            }
        })
        .unwrap_or(base)
        .trim();
    (!stem.is_empty() && !has_control_chars(stem)).then(|| stem.to_owned())
}

pub(in crate::window_focus) fn frontmost_from_win32(
    pid: i32,
    exe_path: Option<&str>,
    window_title: Option<&str>,
) -> Option<FrontmostApp> {
    if pid <= 0 {
        return None;
    }
    let bundle_id = exe_path
        .map(str::trim)
        .filter(|path| !path.is_empty() && !has_control_chars(path))
        .map(ToOwned::to_owned);
    let name = bundle_id
        .as_deref()
        .and_then(exe_display_name)
        .or_else(|| window_title.and_then(sanitize_window_text));
    if bundle_id.is_none() && name.is_none() {
        return None;
    }
    Some(FrontmostApp {
        pid,
        bundle_id,
        name,
    })
}
