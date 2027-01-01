#[cfg(target_os = "linux")]
use std::time::Duration;

use spark_plugin_sdk::macos_ax::{AxCallError, PlatformAccess};

use crate::types::{AxRect, DisplayInfo};

#[cfg(any(target_os = "linux", test))]
pub(crate) mod linux_gnome;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod linux_x11;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod stub;
#[cfg(any(target_os = "windows", test))]
pub(crate) mod windows;
#[cfg(target_os = "windows")]
mod windows_ffi;

#[cfg(test)]
mod tests;

#[cfg(target_os = "macos")]
pub(crate) use macos::{bundle_id, copy_cg_records};

#[cfg(target_os = "linux")]
const LINUX_CMD_TIMEOUT: Duration = Duration::from_millis(600);

#[cfg(target_os = "linux")]
pub(crate) fn run_linux_cmd(program: &str, args: &[&str]) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let started = std::time::Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if started.elapsed() >= LINUX_CMD_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(8)),
            Err(_) => break false,
        }
    };
    let out = reader.join().ok()?;
    ok.then(|| String::from_utf8_lossy(&out).into_owned())
}

pub(crate) fn window_platform_access() -> PlatformAccess {
    #[cfg(target_os = "macos")]
    {
        spark_plugin_sdk::macos_ax::platform_access()
    }
    #[cfg(target_os = "windows")]
    {
        PlatformAccess::Ready
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::linux_platform_access()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        PlatformAccess::Unsupported
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn list_platform_windows() -> Result<Vec<crate::WindowInfo>, AxCallError> {
    #[cfg(target_os = "windows")]
    {
        windows::list_windows()
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::list_windows()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err(AxCallError::Unsupported)
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn focus_platform_window(
    pid: i32,
    title_hint: &str,
    window_id: u32,
) -> Result<String, AxCallError> {
    #[cfg(target_os = "windows")]
    {
        windows::focus_window(pid, title_hint, window_id)
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::focus_window(pid, title_hint, window_id)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (pid, title_hint, window_id);
        Err(AxCallError::Unsupported)
    }
}

pub(crate) fn list_display_infos() -> Result<Vec<DisplayInfo>, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        macos::list_display_infos()
    }
    #[cfg(target_os = "windows")]
    {
        windows::list_screens()
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::list_screens()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        stub::list_display_infos()
    }
}

pub(crate) fn front_window_frame(pid: i32) -> Result<AxRect, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        macos::front_window_frame(pid)
    }
    #[cfg(target_os = "windows")]
    {
        windows::front_window_frame(pid)
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::front_window_frame(pid)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        stub::front_window_frame(pid)
    }
}

pub(crate) fn assign_window_frame(pid: i32, rect: AxRect) -> Result<(), AxCallError> {
    #[cfg(target_os = "macos")]
    {
        macos::assign_window_frame(pid, rect)
    }
    #[cfg(target_os = "windows")]
    {
        windows::set_front_window_frame(pid, rect)
    }
    #[cfg(target_os = "linux")]
    {
        linux_gnome::set_front_window_frame(pid, rect)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        stub::assign_window_frame(pid, rect)
    }
}
