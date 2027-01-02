use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use super::*;

/// Silent non-interactive Win32 `SHFileOperationW` (`FO_DELETE = 3`, `FOF_ALLOWUNDO | FOF_NO_UI = 0x0654`)
/// so locked files or non-recyclable drives return an immediate error instead of popping a hidden modal dialog.
pub(super) const WIN_RECYCLE_BIN_PS: &str = "\
Add-Type -TypeDefinition '\
using System; using System.Runtime.InteropServices; \
public static class SparkRecycle { \
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)] \
  struct SHFILEOPSTRUCT64 { public IntPtr hwnd; public uint wFunc; public string pFrom; public string pTo; public ushort fFlags; public int fAborted; public IntPtr hMap; public string lpszTitle; } \
  [StructLayout(LayoutKind.Sequential, Pack = 1, CharSet = CharSet.Unicode)] \
  struct SHFILEOPSTRUCT32 { public IntPtr hwnd; public uint wFunc; public string pFrom; public string pTo; public ushort fFlags; public int fAborted; public IntPtr hMap; public string lpszTitle; } \
  [DllImport(\"shell32.dll\", EntryPoint = \"SHFileOperationW\", CharSet = CharSet.Unicode)] static extern int SHFileOp64(ref SHFILEOPSTRUCT64 op); \
  [DllImport(\"shell32.dll\", EntryPoint = \"SHFileOperationW\", CharSet = CharSet.Unicode)] static extern int SHFileOp32(ref SHFILEOPSTRUCT32 op); \
  public static void Recycle(string full) { \
    int rc; int aborted; \
    if (IntPtr.Size == 4) { var op = new SHFILEOPSTRUCT32 { wFunc = 3, pFrom = full + \"\\0\\0\", fFlags = 0x0654 }; rc = SHFileOp32(ref op); aborted = op.fAborted; } \
    else { var op = new SHFILEOPSTRUCT64 { wFunc = 3, pFrom = full + \"\\0\\0\", fFlags = 0x0654 }; rc = SHFileOp64(ref op); aborted = op.fAborted; } \
    if (rc != 0 || aborted != 0) { throw new InvalidOperationException(\"SHFileOperationW failed: 0x\" + rc.ToString(\"X\")); } \
  } \
}'; \
$n = [int]$env:SPARK_PATH_COUNT; \
for ($i = 0; $i -lt $n; $i++) { \
  $p = [Environment]::GetEnvironmentVariable(\"SPARK_PATH_$i\"); \
  if ([string]::IsNullOrWhiteSpace($p)) { throw 'Empty path' }; \
  $full = [System.IO.Path]::GetFullPath($p); \
  if ($full.StartsWith('\\\\?\\UNC\\')) { $full = '\\\\' + $full.Substring(8) } elseif ($full.StartsWith('\\\\?\\')) { $full = $full.Substring(4) }; \
  $root = [System.IO.Path]::GetPathRoot($full); \
  if ($full.Length -gt $root.Length) { $full = $full.TrimEnd('\\', '/') }; \
  try { $null = [System.IO.File]::GetAttributes($full) } catch { throw \"Path not found: $full\" }; \
  [SparkRecycle]::Recycle($full) \
}";

const MACOS_TRASH_APPLESCRIPT: &str = "on run argv\n\
  tell application \"Finder\"\n\
    repeat with p in argv\n\
      delete (POSIX file (contents of p) as alias)\n\
    end repeat\n\
  end tell\n\
end run";

pub(super) fn open_paths(paths: &[PathBuf]) -> Result<()> {
    if cfg!(target_os = "macos") {
        return run_checked_cmd(OPEN_BIN, "open", &open_all_args(paths));
    }
    if cfg!(target_os = "windows") {
        for path in paths {
            let (prog, args) = windows_open_argv(path);
            run_explorer_command(prog, &args)?;
        }
        return Ok(());
    }
    let (gio, gio_args) = linux_gio_open_argv(paths);
    let mut cmd = Command::new(gio);
    cmd.args(&gio_args);
    match output_with_timeout(&mut cmd, PLATFORM_CMD_TIMEOUT, "gio open") {
        Ok(output) => ensure_success(gio, &output),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            for path in paths {
                run_checked_cmd(
                    "xdg-open",
                    "xdg-open",
                    &[OsString::from("--"), path.as_os_str().to_os_string()],
                )?;
            }
            Ok(())
        }
        Err(err) => Err(err).context("failed to run gio open"),
    }
}

pub(super) fn open_paths_in_app(app: &str, paths: &[PathBuf]) -> Result<()> {
    if cfg!(target_os = "macos") {
        return run_checked_cmd(OPEN_BIN, "open", &open_in_app_args(app, paths));
    }
    if cfg!(target_os = "windows") {
        let program = resolve_windows_app_command(app);
        let mut cmd = Command::new(&program);
        cmd.args(paths)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_no_window(&mut cmd);
        cmd.spawn()
            .with_context(|| format!("failed to launch {}", program.display()))?;
        return Ok(());
    }
    let program = resolve_linux_app_command(app);
    Command::new(&program)
        .arg("--")
        .args(paths)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to launch {program}"))?;
    Ok(())
}

pub(super) fn reveal_paths(paths: &[PathBuf]) -> Result<()> {
    if cfg!(target_os = "macos") {
        return run_checked_cmd(OPEN_BIN, "open", &reveal_args(paths));
    }
    if cfg!(target_os = "windows") {
        for path in paths {
            let (prog, raw_arg) = windows_reveal_raw_arg(path);
            run_explorer_select_command(prog, &raw_arg)?;
        }
        return Ok(());
    }
    if let Ok((prog, args)) = linux_show_items_argv(paths) {
        let mut cmd = Command::new(prog);
        cmd.args(&args);
        if let Ok(output) = output_with_timeout(&mut cmd, PLATFORM_CMD_TIMEOUT, prog)
            && output.status.success()
        {
            return Ok(());
        }
    }
    for dir in linux_reveal_fallback_dirs(paths) {
        run_checked_cmd(
            "xdg-open",
            "xdg-open",
            &[OsString::from("--"), dir.into_os_string()],
        )?;
    }
    Ok(())
}

pub(super) fn trash_paths(paths: &[PathBuf]) -> Result<()> {
    ensure_all_exist(paths)?;
    if cfg!(target_os = "macos") {
        if Path::new(TRASH_BIN).is_file() {
            let mut args = vec![OsString::from("--")];
            args.extend(paths.iter().map(|p| p.as_os_str().to_os_string()));
            return run_checked_cmd(TRASH_BIN, "trash", &args);
        }
        return run_checked_cmd(
            OSASCRIPT_BIN,
            "osascript",
            &macos_trash_osascript_args(paths),
        );
    }
    if cfg!(target_os = "windows") {
        let (prog, args, envs) = windows_recycle_bin_invocation(paths);
        let mut cmd = Command::new(prog);
        cmd.args(&args).envs(envs);
        apply_no_window(&mut cmd);
        let out = output_with_timeout(&mut cmd, PLATFORM_CMD_TIMEOUT, "Recycle Bin")
            .context("failed to invoke Recycle Bin")?;
        return ensure_success(prog, &out);
    }
    let (prog, args) = linux_trash_argv(paths);
    let mut cmd = Command::new(prog);
    cmd.args(&args);
    match output_with_timeout(&mut cmd, PLATFORM_CMD_TIMEOUT, "gio trash") {
        Ok(out) => ensure_success(prog, &out),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            let trash_dir = dirs::data_local_dir()
                .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
                .context("cannot locate XDG data directory for Trash")?
                .join("Trash");
            xdg_trash_fallback(paths, &trash_dir)
        }
        Err(err) => Err(err).context("failed to run gio trash"),
    }
}

fn ensure_all_exist(paths: &[PathBuf]) -> Result<()> {
    let missing: Vec<String> = paths
        .iter()
        .filter(|path| !path_occupied(path))
        .map(|path| path.display().to_string())
        .collect();
    if !missing.is_empty() {
        bail!("missing paths: {}", missing.join(", "));
    }
    Ok(())
}

pub(super) fn windows_open_argv(path: &Path) -> (&'static str, Vec<OsString>) {
    ("explorer.exe", vec![windows_native_path_arg(path)])
}

/// Formats `/select,"<native_path>"` for `CommandExt::raw_arg` so `explorer.exe` handles
/// filenames containing commas `,` without spaces (e.g. `C:\Docs\a,b.txt`) without splitting.
pub(super) fn windows_reveal_raw_arg(path: &Path) -> (&'static str, OsString) {
    let native = windows_native_path_arg(path);
    if let Some(text) = native.to_str() {
        let sanitized = text.replace('"', "");
        return (
            "explorer.exe",
            OsString::from(format!("/select,\"{sanitized}\"")),
        );
    }
    let mut raw = OsString::from("/select,\"");
    raw.push(native);
    raw.push("\"");
    ("explorer.exe", raw)
}

fn windows_native_path_arg(path: &Path) -> OsString {
    if let Some(raw) = path.to_str()
        && (cfg!(windows) || raw.as_bytes().get(1) == Some(&b':') || raw.starts_with("\\\\"))
    {
        return OsString::from(raw.replace('/', "\\"));
    }
    path.as_os_str().to_os_string()
}

pub(super) fn linux_gio_open_argv(paths: &[PathBuf]) -> (&'static str, Vec<OsString>) {
    let mut args = vec![OsString::from("open"), OsString::from("--")];
    args.extend(paths.iter().map(|p| p.as_os_str().to_os_string()));
    ("gio", args)
}

pub(super) fn linux_trash_argv(paths: &[PathBuf]) -> (&'static str, Vec<OsString>) {
    let mut args = vec![OsString::from("trash"), OsString::from("--")];
    args.extend(paths.iter().map(|p| p.as_os_str().to_os_string()));
    ("gio", args)
}

pub(super) fn macos_trash_osascript_args(paths: &[PathBuf]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-e"),
        OsString::from(MACOS_TRASH_APPLESCRIPT),
        OsString::from("--"),
    ];
    args.extend(paths.iter().map(|p| p.as_os_str().to_os_string()));
    args
}

pub(super) fn windows_recycle_bin_invocation(
    paths: &[PathBuf],
) -> (&'static str, Vec<OsString>, Vec<(String, OsString)>) {
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        WIN_RECYCLE_BIN_PS,
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    let mut envs = Vec::with_capacity(paths.len() + 1);
    envs.push((
        "SPARK_PATH_COUNT".to_string(),
        OsString::from(paths.len().to_string()),
    ));
    for (idx, path) in paths.iter().enumerate() {
        envs.push((format!("SPARK_PATH_{idx}"), windows_native_path_arg(path)));
    }
    ("powershell.exe", args, envs)
}

/// Formats Unix seconds into Freedesktop Trash `YYYY-MM-DDTHH:MM:SS` UTC via Howard Hinnant's civil-from-days.
pub(super) fn format_utc_trash_timestamp(unix_secs: u64) -> String {
    let days = i64::try_from(unix_secs / 86_400).unwrap_or(0);
    let rem = unix_secs % 86_400;
    let (hour, minute, second) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}")
}

/// Percent-encodes all bytes outside `[A-Za-z0-9._~/-]` for Freedesktop `.trashinfo` `Path=`.
pub(super) fn encode_trashinfo_path_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'/' | b'-') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(super) fn encode_trashinfo_path(src: &Path) -> String {
    let abs = lexical_absolute(src).unwrap_or_else(|| src.to_path_buf());
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        encode_trashinfo_path_bytes(abs.as_os_str().as_bytes())
    }
    #[cfg(not(unix))]
    {
        encode_trashinfo_path_bytes(abs.to_string_lossy().as_bytes())
    }
}

pub(super) fn xdg_trash_fallback(paths: &[PathBuf], trash_root: &Path) -> Result<()> {
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    fs::create_dir_all(&files_dir).context("failed to create XDG Trash/files")?;
    fs::create_dir_all(&info_dir).context("failed to create XDG Trash/info")?;
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let deletion_date = format_utc_trash_timestamp(now_secs);
    for src in paths {
        let base = display_name(src);
        let encoded_path = encode_trashinfo_path(src);
        let mut chosen = None;
        for attempt in 1..10_000usize {
            let name = if attempt == 1 {
                base.clone()
            } else {
                disambiguate_name(&base, attempt)
            };
            let info_path = info_dir.join(format!("{name}.trashinfo"));
            let dest_path = files_dir.join(&name);
            if path_occupied(&dest_path) {
                continue;
            }
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&info_path)
            {
                Ok(mut file) => {
                    let body = format!(
                        "[Trash Info]\nPath={encoded_path}\nDeletionDate={deletion_date}\n"
                    );
                    file.write_all(body.as_bytes())?;
                    chosen = Some((dest_path, info_path));
                    break;
                }
                Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err).context("failed to write .trashinfo"),
            }
        }
        let Some((dest_path, info_path)) = chosen else {
            bail!("could not reserve XDG trash slot for {}", src.display());
        };
        if let Err(err) = move_one(src, &dest_path) {
            let _ = fs::remove_file(&info_path);
            return Err(err);
        }
    }
    Ok(())
}
