use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::sync::CancellationToken;

use super::truncate_chars_cow;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
pub const MAX_COMMAND_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    pub program: String,
    pub args: Vec<String>,
}

impl ShellCommand {
    pub fn new(
        program: impl AsRef<std::ffi::OsStr>,
        args: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            program: program.as_ref().to_string_lossy().into_owned(),
            args: args.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

fn validate_command(command: &ShellCommand) -> anyhow::Result<()> {
    if command.program.trim().is_empty() {
        anyhow::bail!("command program must not be empty");
    }
    if command.program.contains('\0') || command.args.iter().any(|arg| arg.contains('\0')) {
        anyhow::bail!("command contains interior NUL byte");
    }
    Ok(())
}

pub async fn run_command(
    command: &ShellCommand,
    cancel: &CancellationToken,
) -> anyhow::Result<CommandOutput> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    validate_command(command)?;
    let mut process = tokio::process::Command::new(&command.program);
    process
        .args(&command.args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = process
        .spawn()
        .with_context(|| format!("failed to run {}", command.program))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let collect = async {
        tokio::join!(
            read_capped_pipe(stdout_pipe, MAX_COMMAND_OUTPUT_BYTES),
            read_capped_pipe(stderr_pipe, MAX_COMMAND_OUTPUT_BYTES),
            child.wait(),
        )
    };
    let timeout = tokio::time::sleep(COMMAND_TIMEOUT);
    tokio::pin!(timeout);
    let (stdout, stderr, status) = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            anyhow::bail!("cancelled");
        }
        () = &mut timeout => {
            let _ = child.kill().await;
            anyhow::bail!("{} timed out", command.program);
        }
        done = collect => done,
    };
    let status = status.with_context(|| format!("{} failed", command.program))?;
    let stdout = stdout.with_context(|| format!("{} stdout read failed", command.program))?;
    let stderr = stderr.with_context(|| format!("{} stderr read failed", command.program))?;
    Ok(CommandOutput {
        ok: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

async fn read_capped_pipe<R: AsyncRead + Unpin>(
    pipe: Option<R>,
    max_bytes: usize,
) -> std::io::Result<Vec<u8>> {
    let Some(mut pipe) = pipe else {
        return Ok(Vec::new());
    };
    let mut buf = Vec::new();
    (&mut pipe)
        .take(max_bytes as u64)
        .read_to_end(&mut buf)
        .await?;
    if buf.len() >= max_bytes {
        let mut discard = [0u8; 8192];
        while pipe.read(&mut discard).await? > 0 {}
    }
    Ok(buf)
}

pub fn command_error(program: &str, output: &CommandOutput) -> anyhow::Error {
    let detail = output.stderr.trim();
    if detail.is_empty() {
        anyhow::anyhow!("{program} exited with an error")
    } else {
        anyhow::anyhow!(
            "{program} exited with an error: {}",
            truncate_chars_cow(detail, 180)
        )
    }
}

pub fn is_executable(path: &Path) -> bool {
    if path.as_os_str().is_empty() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub fn find_executable(
    names: &[&str],
    extra_dirs: &[PathBuf],
    absolute: &[PathBuf],
) -> Option<PathBuf> {
    for path in absolute {
        if is_executable(path) {
            return Some(path.clone());
        }
    }
    if names.iter().all(|name| name.trim().is_empty()) {
        return None;
    }
    let path_var = std::env::var_os("PATH");
    let env_dirs = path_var
        .as_deref()
        .into_iter()
        .flat_map(std::env::split_paths);
    for directory in env_dirs {
        if let Some(found) = probe_dir_for_names(&directory, names) {
            return Some(found);
        }
    }
    for directory in extra_dirs {
        if let Some(found) = probe_dir_for_names(directory, names) {
            return Some(found);
        }
    }
    None
}

fn probe_dir_for_names(directory: &Path, names: &[&str]) -> Option<PathBuf> {
    if directory.as_os_str().is_empty() {
        return None;
    }
    for raw_name in names {
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let direct = directory.join(name);
        if is_executable(&direct) {
            return Some(direct);
        }
        #[cfg(windows)]
        if !has_ascii_exe_suffix(name) {
            let with_exe = directory.join(format!("{name}.exe"));
            if is_executable(&with_exe) {
                return Some(with_exe);
            }
        }
    }
    None
}

#[cfg(windows)]
fn has_ascii_exe_suffix(name: &str) -> bool {
    name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".exe")
}

pub async fn spawn_detached(
    command: &ShellCommand,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    validate_command(command)?;
    let mut process = tokio::process::Command::new(&command.program);
    process
        .args(&command.args)
        .kill_on_drop(false)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        process.process_group(0);
    }
    process
        .spawn()
        .with_context(|| format!("failed to launch {}", command.program))?;
    Ok(())
}

pub async fn blocking<T, F>(cancel: &CancellationToken, work: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    if cancel.is_cancelled() {
        return None;
    }
    let task = tokio::task::spawn_blocking(work);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        joined = task => joined.ok(),
    }
}
