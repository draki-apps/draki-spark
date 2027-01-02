use std::path::PathBuf;

use super::{
    Descendant, MAX_DESCENDANTS, MAX_PROCESS_DEPTH, choose_descendant, is_interactive_shell,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct WinProcRow {
    pub pid: i32,
    pub parent_pid: i32,
    pub exe_name: String,
}

pub(super) fn collect_win_descendants(rows: &[WinProcRow], root_pid: i32) -> Vec<Descendant> {
    let mut descendants = Vec::new();
    if root_pid <= 0 {
        return descendants;
    }
    let mut frontier = vec![root_pid];
    for depth in 1..=MAX_PROCESS_DEPTH {
        let mut next = Vec::new();
        for parent in frontier {
            if descendants.len() >= MAX_DESCENDANTS {
                return descendants;
            }
            for row in rows
                .iter()
                .filter(|r| r.parent_pid == parent && r.pid != parent)
            {
                if descendants.len() >= MAX_DESCENDANTS {
                    break;
                }
                descendants.push(Descendant {
                    pid: row.pid,
                    depth,
                    name: row.exe_name.clone(),
                    foreground: is_interactive_shell(&row.exe_name),
                });
                next.push(row.pid);
            }
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    descendants
}

#[cfg(test)]
pub(super) fn choose_windows_terminal_target(rows: &[WinProcRow], root_pid: i32) -> Option<i32> {
    if root_pid <= 0 {
        return None;
    }
    let descendants = collect_win_descendants(rows, root_pid);
    if let Some(chosen) = choose_descendant(&descendants) {
        return Some(chosen.pid);
    }
    rows.iter()
        .find(|r| r.pid == root_pid && is_interactive_shell(&r.exe_name))
        .map(|r| r.pid)
        .or(Some(root_pid))
}

/// Extracts a Windows filesystem directory from a terminal window title such as
/// `PS C:\Work\Spark>`, `Administrator: PowerShell - C:\Work\Spark`, or `C:\Work\Spark`.
pub(super) fn parse_windows_terminal_title_cwd(title: &str) -> Option<PathBuf> {
    let trimmed = title.trim();
    if trimmed.is_empty() || super::super::paths::str_has_control_chars(trimmed) {
        return None;
    }
    let bytes = trimmed.as_bytes();
    for idx in 0..bytes.len().saturating_sub(2) {
        if bytes[idx].is_ascii_alphabetic()
            && bytes[idx + 1] == b':'
            && matches!(bytes[idx + 2], b'\\' | b'/')
        {
            let slice = &trimmed[idx..];
            let end = slice
                .find(['>', '|', '"', '<', '*', '?'])
                .unwrap_or(slice.len());
            let candidate = slice[..end].trim().replace('/', "\\");
            let cleaned = if candidate.len() > 3 {
                candidate.trim_end_matches('\\').to_owned()
            } else {
                candidate
            };
            if !cleaned.is_empty() && !super::super::paths::str_has_control_chars(&cleaned) {
                return Some(PathBuf::from(cleaned));
            }
        }
    }
    None
}

/// Decodes a `CURDIR.DosPath` UTF-16 buffer read from an external process PEB,
/// truncating at the first interior NUL in case `SetCurrentDirectoryW` raced concurrently.
pub(super) fn decode_peb_cwd_utf16(utf16: &[u16]) -> Option<PathBuf> {
    let end = utf16.iter().position(|&ch| ch == 0).unwrap_or(utf16.len());
    let raw_text = String::from_utf16_lossy(&utf16[..end]);
    let trimmed = raw_text.trim();
    let cleaned = if trimmed.len() > 3 {
        trimmed.trim_end_matches('\\')
    } else {
        trimmed
    };
    (!cleaned.is_empty() && !super::super::paths::str_has_control_chars(cleaned))
        .then(|| PathBuf::from(cleaned))
}

#[cfg(target_os = "windows")]
pub(super) fn probe_windows_terminal_cwd(root_pid: i32) -> Option<PathBuf> {
    if root_pid <= 0 {
        return None;
    }
    let rows = snapshot_win_processes();
    let descendants = collect_win_descendants(&rows, root_pid);
    let mut candidate_pids = Vec::new();
    if let Some(chosen) = choose_descendant(&descendants) {
        candidate_pids.push(chosen.pid);
    }
    for item in descendants.iter().rev() {
        if !candidate_pids.contains(&item.pid) {
            candidate_pids.push(item.pid);
        }
    }
    if !candidate_pids.contains(&root_pid) {
        candidate_pids.push(root_pid);
    }
    for pid in candidate_pids {
        if let Some(cwd) = unsafe { read_win32_peb_cwd(pid as u32) }
            && cwd.is_dir()
        {
            return Some(cwd);
        }
    }
    let title = super::super::win32_ffi::window_title_for_pid(root_pid)?;
    let parsed = parse_windows_terminal_title_cwd(&title)?;
    parsed.is_dir().then_some(parsed)
}

#[cfg(target_os = "windows")]
fn snapshot_win_processes() -> Vec<WinProcRow> {
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const INVALID_HANDLE: isize = -1;

    #[allow(dead_code)]
    #[repr(C)]
    struct ProcessEntry32W {
        size: u32,
        usage: u32,
        process_id: u32,
        default_heap_id: usize,
        module_id: u32,
        threads: u32,
        parent_process_id: u32,
        pri_class_base: i32,
        flags: u32,
        exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> isize;
        fn Process32FirstW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: isize, entry: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    let mut rows = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == 0 || snap == INVALID_HANDLE {
            return rows;
        }
        let mut entry: ProcessEntry32W = std::mem::zeroed();
        entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
        let mut ok = Process32FirstW(snap, &raw mut entry);
        while ok != 0 {
            let len = entry
                .exe_file
                .iter()
                .position(|ch| *ch == 0)
                .unwrap_or(entry.exe_file.len());
            let exe_name = String::from_utf16_lossy(&entry.exe_file[..len]);
            if let (Ok(pid), Ok(parent_pid)) = (
                i32::try_from(entry.process_id),
                i32::try_from(entry.parent_process_id),
            ) && pid > 0
            {
                rows.push(WinProcRow {
                    pid,
                    parent_pid,
                    exe_name,
                });
            }
            ok = Process32NextW(snap, &raw mut entry);
        }
        let _ = CloseHandle(snap);
    }
    rows
}

#[cfg(target_os = "windows")]
unsafe fn read_win32_peb_cwd(pid: u32) -> Option<PathBuf> {
    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_VM_READ: u32 = 0x0010;
    #[cfg(target_pointer_width = "64")]
    const PEB_PARAMS_OFFSET: usize = 0x20;
    #[cfg(target_pointer_width = "32")]
    const PEB_PARAMS_OFFSET: usize = 0x10;
    #[cfg(target_pointer_width = "64")]
    const CURDIR_DOSPATH_OFFSET: usize = 0x38;
    #[cfg(target_pointer_width = "32")]
    const CURDIR_DOSPATH_OFFSET: usize = 0x24;

    #[allow(dead_code)]
    #[repr(C)]
    struct ProcessBasicInformation {
        reserved1: usize,
        peb_base_address: usize,
        reserved2: [usize; 2],
        unique_process_id: usize,
        reserved3: usize,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct UnicodeString {
        length: u16,
        maximum_length: u16,
        #[cfg(target_pointer_width = "64")]
        _pad: u32,
        buffer: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn IsWow64Process(process: isize, wow64_process: *mut i32) -> i32;
        fn ReadProcessMemory(
            process: isize,
            base: *const std::ffi::c_void,
            buf: *mut std::ffi::c_void,
            size: usize,
            read: *mut usize,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(
            process: isize,
            info_class: u32,
            info: *mut std::ffi::c_void,
            info_len: u32,
            return_len: *mut u32,
        ) -> i32;
    }

    struct Handle(isize);
    impl Drop for Handle {
        fn drop(&mut self) {
            if self.0 == 0 {
                return;
            }
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    let raw = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if raw == 0 {
        return None;
    }
    let proc_handle = Handle(raw);
    let mut is_wow64 = 0i32;
    if unsafe { IsWow64Process(proc_handle.0, &raw mut is_wow64) } == 0 || is_wow64 != 0 {
        return None;
    }
    let mut pbi: ProcessBasicInformation = unsafe { std::mem::zeroed() };
    let mut ret_len = 0u32;
    let status = unsafe {
        NtQueryInformationProcess(
            proc_handle.0,
            0,
            (&raw mut pbi).cast(),
            std::mem::size_of::<ProcessBasicInformation>() as u32,
            &raw mut ret_len,
        )
    };
    if status != 0 || pbi.peb_base_address == 0 {
        return None;
    }
    let params_addr = pbi.peb_base_address.checked_add(PEB_PARAMS_OFFSET)?;
    let expected_params = std::mem::size_of::<usize>();
    let mut params_ptr = 0usize;
    let mut bytes_read = 0usize;
    let ok_params = unsafe {
        ReadProcessMemory(
            proc_handle.0,
            params_addr as *const _,
            (&raw mut params_ptr).cast(),
            expected_params,
            &raw mut bytes_read,
        )
    };
    if ok_params == 0 || bytes_read != expected_params || params_ptr == 0 {
        return None;
    }
    let curdir_addr = params_ptr.checked_add(CURDIR_DOSPATH_OFFSET)?;
    let expected_curdir = std::mem::size_of::<UnicodeString>();
    let mut dos_path: UnicodeString = unsafe { std::mem::zeroed() };
    bytes_read = 0;
    let ok_curdir = unsafe {
        ReadProcessMemory(
            proc_handle.0,
            curdir_addr as *const _,
            (&raw mut dos_path).cast(),
            expected_curdir,
            &raw mut bytes_read,
        )
    };
    let u16_len = (dos_path.length as usize) / 2;
    if ok_curdir == 0
        || bytes_read != expected_curdir
        || dos_path.buffer == 0
        || u16_len == 0
        || u16_len > 16_384
    {
        return None;
    }
    let expected_str = u16_len.checked_mul(2)?;
    let mut utf16 = vec![0u16; u16_len];
    bytes_read = 0;
    let ok_str = unsafe {
        ReadProcessMemory(
            proc_handle.0,
            dos_path.buffer as *const _,
            utf16.as_mut_ptr().cast(),
            expected_str,
            &raw mut bytes_read,
        )
    };
    if ok_str == 0 || bytes_read != expected_str {
        return None;
    }
    decode_peb_cwd_utf16(&utf16)
}
