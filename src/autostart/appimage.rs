//! Linux AppImage executable path resolution for XDG autostart registration.

use std::ffi::OsStr;
use std::path::PathBuf;

/// Validates a Linux `APPIMAGE` environment variable so XDG autostart targets the persistent
/// `.AppImage` file rather than the ephemeral `/tmp/.mount_*` FUSE mountpoint.
///
/// Rejects empty or whitespace-only values, non-UTF-8 bytes, relative paths, root/directory
/// paths, `.` / `..` tail segments, and any control characters (including `\n`, `\r`, `\t`, `\0`).
pub(crate) fn validate_linux_appimage_path(raw: &OsStr) -> Option<PathBuf> {
    if raw.is_empty() {
        return None;
    }
    let text = raw.to_str()?;
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return None;
    }
    if !text.starts_with('/') || text.ends_with('/') {
        return None;
    }
    let tail = text.rsplit('/').next().unwrap_or("");
    if tail.is_empty() || tail == "." || tail == ".." {
        return None;
    }
    Some(PathBuf::from(text))
}

pub(crate) fn resolve_autostart_exe_with(
    is_linux: bool,
    appimage_env: Option<&OsStr>,
    current_exe: Result<PathBuf, &'static str>,
    current_dir: Result<PathBuf, &'static str>,
) -> Result<PathBuf, String> {
    if is_linux && let Some(appimage) = appimage_env.and_then(validate_linux_appimage_path) {
        return Ok(appimage);
    }
    let exe = current_exe.map_err(str::to_string)?;
    if exe.is_absolute() {
        Ok(exe)
    } else {
        current_dir.map(|cwd| cwd.join(exe)).map_err(str::to_string)
    }
}
