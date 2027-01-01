use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::truncate_chars;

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

pub async fn run_command(
    command: &ShellCommand,
    cancel: &CancellationToken,
) -> anyhow::Result<CommandOutput> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let mut process = tokio::process::Command::new(&command.program);
    process
        .args(&command.args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = process
        .spawn()
        .with_context(|| format!("failed to run {}", command.program))?;
    let wait = child.wait_with_output();
    tokio::pin!(wait);
    let timeout = tokio::time::sleep(Duration::from_secs(15));
    tokio::pin!(timeout);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            anyhow::bail!("cancelled");
        }
        () = &mut timeout => {
            anyhow::bail!("{} timed out", command.program);
        }
        result = &mut wait => {
            let output = result.with_context(|| format!("{} failed", command.program))?;
            Ok(CommandOutput {
                ok: output.status.success(),
                stdout: String::from_utf8_lossy(&output.stdout).to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            })
        }
    }
}

pub fn command_error(program: &str, output: &CommandOutput) -> anyhow::Error {
    let detail = output.stderr.trim();
    if detail.is_empty() {
        anyhow::anyhow!("{program} exited with an error")
    } else {
        anyhow::anyhow!(
            "{program} exited with an error: {}",
            truncate_chars(detail, 180)
        )
    }
}

pub fn is_executable(path: &Path) -> bool {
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
    let mut dirs = Vec::new();
    if let Some(path_var) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path_var));
    }
    dirs.extend(extra_dirs.iter().cloned());
    for directory in dirs {
        for name in names {
            for candidate in executable_names(name) {
                let path = directory.join(&candidate);
                if is_executable(&path) {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn executable_names(name: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        let mut names = vec![name.to_owned()];
        if !name.to_ascii_lowercase().ends_with(".exe") {
            names.push(format!("{name}.exe"));
        }
        names
    }
    #[cfg(not(windows))]
    {
        vec![name.to_owned()]
    }
}

pub async fn spawn_detached(
    command: &ShellCommand,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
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
