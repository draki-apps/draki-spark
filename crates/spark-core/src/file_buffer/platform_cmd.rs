use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::*;

pub(super) const PLATFORM_CMD_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_CMD_PIPE_BYTES: u64 = 64 * 1024;

pub(super) fn apply_no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

pub(super) fn output_with_timeout(
    cmd: &mut Command,
    timeout: Duration,
    label: &str,
) -> io::Result<Output> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let out_task = thread::spawn(move || drain_pipe_capped(stdout));
    let err_task = thread::spawn(move || drain_pipe_capped(stderr));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_task.join();
                let _ = err_task.join();
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    format!("{label} timed out after {}s", timeout.as_secs()),
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(15)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_task.join();
                let _ = err_task.join();
                return Err(err);
            }
        }
    };
    Ok(Output {
        status,
        stdout: out_task.join().unwrap_or_default(),
        stderr: err_task.join().unwrap_or_default(),
    })
}

fn drain_pipe_capped(pipe: Option<impl Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return buf;
    };
    let _ = (&mut pipe).take(MAX_CMD_PIPE_BYTES).read_to_end(&mut buf);
    let mut sink = [0_u8; 4096];
    while matches!(pipe.read(&mut sink), Ok(n) if n > 0) {}
    buf
}

pub(super) fn run_checked_cmd(bin: &str, label: &str, args: &[OsString]) -> Result<()> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    let output = output_with_timeout(&mut cmd, PLATFORM_CMD_TIMEOUT, label)
        .with_context(|| format!("failed to run {bin}"))?;
    ensure_success(label, &output)
}

pub(super) fn run_explorer_command(program: &str, args: &[OsString]) -> Result<()> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    finish_explorer_command(&mut cmd, program)
}

pub(super) fn run_explorer_select_command(program: &str, raw_arg: &OsStr) -> Result<()> {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(raw_arg);
    }
    #[cfg(not(windows))]
    {
        cmd.arg(raw_arg);
    }
    finish_explorer_command(&mut cmd, program)
}

fn finish_explorer_command(cmd: &mut Command, program: &str) -> Result<()> {
    apply_no_window(cmd);
    let output = output_with_timeout(cmd, PLATFORM_CMD_TIMEOUT, program)
        .with_context(|| format!("failed to run {program}"))?;
    if output.status.success() || (output.status.code() == Some(1) && output.stderr.is_empty()) {
        return Ok(());
    }
    ensure_success(program, &output)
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
