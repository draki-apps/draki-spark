use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use super::*;

pub(super) const WIN_RECYCLE_BIN_PS: &str = "Add-Type -AssemblyName Microsoft.VisualBasic; \
$n = [int]$env:SPARK_PATH_COUNT; \
for ($i = 0; $i -lt $n; $i++) { \
  $p = [Environment]::GetEnvironmentVariable(\"SPARK_PATH_$i\"); \
  if ([System.IO.Directory]::Exists($p)) { \
    [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, 'OnlyErrorDialogs', 'SendToRecycleBin') \
  } elseif ([System.IO.File]::Exists($p)) { \
    [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, 'OnlyErrorDialogs', 'SendToRecycleBin') \
  } else { throw \"Path not found: $p\" } \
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
    match Command::new(gio)
        .args(&gio_args)
        .stdin(Stdio::null())
        .output()
    {
        Ok(output) => ensure_success(gio, &output),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            for path in paths {
                run_checked_cmd("xdg-open", "xdg-open", &[path.as_os_str().to_os_string()])?;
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
            let (prog, args) = windows_reveal_argv(path);
            run_explorer_command(prog, &args)?;
        }
        return Ok(());
    }
    if let Ok((prog, args)) = linux_show_items_argv(paths)
        && let Ok(output) = Command::new(prog).args(&args).stdin(Stdio::null()).output()
        && output.status.success()
    {
        return Ok(());
    }
    for dir in linux_reveal_fallback_dirs(paths) {
        run_checked_cmd("xdg-open", "xdg-open", &[dir.into_os_string()])?;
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
        cmd.args(&args).envs(envs).stdin(Stdio::null());
        apply_no_window(&mut cmd);
        let out = cmd.output().context("failed to invoke Recycle Bin")?;
        return ensure_success(prog, &out);
    }
    let (prog, args) = linux_trash_argv(paths);
    match Command::new(prog).args(&args).stdin(Stdio::null()).output() {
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

pub(super) fn windows_reveal_argv(path: &Path) -> (&'static str, Vec<OsString>) {
    let mut select = OsString::from("/select,");
    select.push(windows_native_path_arg(path));
    ("explorer.exe", vec![select])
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
    let mut args = vec![OsString::from("open")];
    args.extend(paths.iter().map(|p| p.as_os_str().to_os_string()));
    ("gio", args)
}

pub(super) fn linux_show_items_argv(paths: &[PathBuf]) -> Result<(&'static str, Vec<OsString>)> {
    ensure_nonempty(paths)?;
    let uris: Vec<String> = paths
        .iter()
        .map(|p| Ok(format!("'{}'", file_uri_for_dbus(p)?)))
        .collect::<Result<_>>()?;
    let array_arg = format!("[{}]", uris.join(", "));
    let args = [
        "call",
        "--session",
        "--dest",
        "org.freedesktop.FileManager1",
        "--object-path",
        "/org/freedesktop/FileManager1",
        "--method",
        "org.freedesktop.FileManager1.ShowItems",
        &array_arg,
        "",
    ]
    .into_iter()
    .map(OsString::from)
    .collect();
    Ok(("gdbus", args))
}

pub(super) fn file_uri_for_dbus(path: &Path) -> Result<String> {
    let abs = lexical_absolute(path).unwrap_or_else(|| path.to_path_buf());
    if let Ok(url) = url::Url::from_file_path(&abs) {
        return Ok(url.as_str().replace('\'', "%27"));
    }
    let raw = abs.to_string_lossy().replace('\\', "/");
    let mut encoded = String::from("file://");
    if !raw.starts_with('/') {
        encoded.push('/');
    }
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Ok(encoded)
}

pub(super) fn linux_reveal_fallback_dirs(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for path in paths {
        let dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(path)
            .to_path_buf();
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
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

pub(super) fn xdg_trash_fallback(paths: &[PathBuf], trash_root: &Path) -> Result<()> {
    let files_dir = trash_root.join("files");
    let info_dir = trash_root.join("info");
    fs::create_dir_all(&files_dir).context("failed to create XDG Trash/files")?;
    fs::create_dir_all(&info_dir).context("failed to create XDG Trash/info")?;
    let epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    for src in paths {
        let base = display_name(src);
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
                        "[Trash Info]\nPath={}\nDeletionDate=1970-01-01T00:00:00\n# epoch={epoch}\n",
                        src.to_string_lossy()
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

pub(super) fn resolve_linux_app_command(app: &str) -> String {
    if app.eq_ignore_ascii_case(VS_CODE_APP_NAME) {
        "code".to_string()
    } else {
        app.to_string()
    }
}

pub(super) fn resolve_windows_app_command(app: &str) -> PathBuf {
    if app.eq_ignore_ascii_case(VS_CODE_APP_NAME) {
        for (var, sub) in [
            ("LOCALAPPDATA", r"Programs\Microsoft VS Code\Code.exe"),
            ("ProgramFiles", r"Microsoft VS Code\Code.exe"),
        ] {
            if let Some(base) = std::env::var_os(var) {
                let candidate = PathBuf::from(base).join(sub);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
        return PathBuf::from("code.cmd");
    }
    PathBuf::from(app)
}

fn run_checked_cmd(bin: &str, label: &str, args: &[OsString]) -> Result<()> {
    let output = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to run {bin}"))?;
    ensure_success(label, &output)
}

fn run_explorer_command(program: &str, args: &[OsString]) -> Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    apply_no_window(&mut cmd);
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {program}"))?;
    if output.status.success() || (output.status.code() == Some(1) && output.stderr.is_empty()) {
        return Ok(());
    }
    ensure_success(program, &output)
}

fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}
