#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::time::Duration;

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) const APPLESCRIPT_TIMEOUT: Duration = Duration::from_millis(300);
#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) const AUX_COMMAND_TIMEOUT: Duration = Duration::from_millis(200);

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn run_osascript(script: &str, timeout: Duration) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        run_command_utf8("/usr/bin/osascript", &["-e", script], timeout)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (script, timeout);
        None
    }
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(crate) fn run_command_utf8(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    let bytes = run_command_with_env(program, args, &[], timeout)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn run_command(program: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    run_command_with_env(program, args, &[], timeout)
}

#[cfg_attr(target_os = "windows", allow(dead_code))]
pub(super) fn run_command_with_env(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    timeout: Duration,
) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    struct KillOnDrop(Option<std::process::Child>);
    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (key, val) in envs {
        command.env(key, val);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stdout.read_to_end(&mut output);
        output
    });
    let mut guard = KillOnDrop(Some(child));
    let started = Instant::now();
    let status = loop {
        let Some(child) = guard.0.as_mut() else {
            break None;
        };
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => break None,
            Ok(None) => thread::sleep(Duration::from_millis(8)),
            Err(_) => break None,
        }
    };
    let succeeded = status.is_some_and(|status| status.success());
    if succeeded {
        drop(guard.0.take());
    }
    drop(guard);
    let output = reader.join().ok()?;
    succeeded.then_some(output)
}

#[cfg(target_os = "macos")]
const PROC_PIDVNODEPATHINFO: i32 = 9;
#[cfg(target_os = "macos")]
const MAXPATHLEN: usize = 1024;

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VinfoStat {
    vst_dev: u32,
    vst_mode: u16,
    vst_nlink: u16,
    vst_ino: u64,
    vst_uid: u32,
    vst_gid: u32,
    vst_atime: i64,
    vst_atimensec: i64,
    vst_mtime: i64,
    vst_mtimensec: i64,
    vst_ctime: i64,
    vst_ctimensec: i64,
    vst_birthtime: i64,
    vst_birthtimensec: i64,
    vst_size: i64,
    vst_blocks: i64,
    vst_blksize: i32,
    vst_flags: u32,
    vst_gen: u32,
    vst_rdev: u32,
    vst_qspare: [i64; 2],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct Fsid {
    val: [i32; 2],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VnodeInfo {
    vi_stat: VinfoStat,
    vi_type: i32,
    vi_pad: i32,
    vi_fsid: Fsid,
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct VnodeInfoPath {
    vip_vi: VnodeInfo,
    vip_path: [u8; MAXPATHLEN],
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[allow(dead_code)]
struct ProcVnodePathInfo {
    pvi_cdir: VnodeInfoPath,
    pvi_rdir: VnodeInfoPath,
}

#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::size_of::<ProcVnodePathInfo>() == 2352);
#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::offset_of!(ProcVnodePathInfo, pvi_rdir) == 1176);
#[cfg(target_os = "macos")]
const _: () = assert!(std::mem::offset_of!(VnodeInfoPath, vip_path) == 152);

#[cfg(target_os = "macos")]
#[link(name = "proc")]
unsafe extern "C" {
    fn proc_pidinfo(
        pid: i32,
        flavor: i32,
        arg: u64,
        buffer: *mut std::ffi::c_void,
        buffersize: i32,
    ) -> i32;
}

#[cfg(target_os = "macos")]
pub(super) fn cwd_from_proc_pidinfo(pid: i32) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    if pid <= 0 {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<ProcVnodePathInfo>::zeroed();
    let written = unsafe {
        proc_pidinfo(
            pid,
            PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast(),
            std::mem::size_of::<ProcVnodePathInfo>() as i32,
        )
    };
    if written <= 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    let bytes = &info.pvi_cdir.vip_path;
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    if end == 0 {
        return None;
    }
    let path = PathBuf::from(OsStr::from_bytes(&bytes[..end]));
    if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    }
}

pub(super) fn read_focused_ax_document(pid: i32) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        super::ax::focused_document(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        None
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    use std::fs;

    #[cfg(target_os = "macos")]
    #[test]
    fn proc_pidinfo_reads_this_process_cwd() {
        let expected = std::env::current_dir().unwrap();
        let actual =
            super::cwd_from_proc_pidinfo(std::process::id() as i32).expect("proc_pidinfo cwd");
        assert!(actual.is_dir());
        assert_eq!(
            fs::canonicalize(&actual).unwrap(),
            fs::canonicalize(&expected).unwrap(),
            "proc_pidinfo returned {actual:?}, current_dir is {expected:?}"
        );
    }
}
