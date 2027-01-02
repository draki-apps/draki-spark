//! Hardened direct-`argv` subprocess execution with kill-on-drop, bounded timeouts,
//! bounded stdout/stderr capture, zero shell invocation, and actionable errors.

use std::io::Read;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

pub(super) const DEFAULT_COMMAND_TIMEOUT: Duration = Duration::from_secs(8);
pub(super) const MAX_CAPTURE_BYTES: usize = 16 * 1024;
const MAX_PIPE_DISCARD_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BoundedOutput {
    pub(super) status: Option<i32>,
    pub(super) success: bool,
    pub(super) stdout: String,
    pub(super) stderr: String,
    pub(super) stdout_truncated: bool,
    pub(super) stderr_truncated: bool,
}

#[derive(Debug)]
pub(super) enum ExecError {
    InvalidArgv(String),
    Unavailable {
        program: String,
        detail: String,
    },
    SpawnFailed {
        program: String,
        detail: String,
    },
    TimedOut {
        program: String,
        timeout: Duration,
    },
    NonZeroExit {
        program: String,
        code: Option<i32>,
        stderr: String,
    },
}

impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidArgv(msg) => write!(f, "invalid system command argv: {msg}"),
            Self::Unavailable { program, detail } => {
                write!(f, "OS utility `{program}` is unavailable ({detail})")
            }
            Self::SpawnFailed { program, detail } => {
                write!(f, "failed to launch `{program}`: {detail}")
            }
            Self::TimedOut { program, timeout } => {
                write!(
                    f,
                    "`{program}` timed out after {}ms and was terminated",
                    timeout.as_millis()
                )
            }
            Self::NonZeroExit {
                program,
                code,
                stderr,
            } => {
                let code_label = code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "signal".to_string());
                let trimmed = stderr.trim();
                if trimmed.is_empty() {
                    write!(f, "`{program}` exited with status {code_label}")
                } else {
                    write!(f, "`{program}` exited with status {code_label}: {trimmed}")
                }
            }
        }
    }
}

/// RAII child-process guard that terminates and reaps the subprocess if dropped while armed.
pub(super) struct ChildKillGuard {
    child: Child,
    armed: bool,
}

impl ChildKillGuard {
    pub(super) fn new(child: Child) -> Self {
        Self { child, armed: true }
    }

    pub(super) fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        let status = self.child.try_wait()?;
        if status.is_some() {
            self.armed = false;
        }
        Ok(status)
    }

    pub(super) fn detach_without_kill(&mut self) {
        self.armed = false;
    }
}

impl Drop for ChildKillGuard {
    fn drop(&mut self) {
        if !(self.armed) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Validates that `argv` invokes a direct binary without shell interpreters or NUL bytes.
pub(super) fn validate_argv<'a>(
    argv: &'a [&'a str],
) -> Result<(&'a str, &'a [&'a str]), ExecError> {
    let Some((&program, args)) = argv.split_first() else {
        return Err(ExecError::InvalidArgv("missing program name".to_string()));
    };
    let trimmed = program.trim();
    if trimmed.is_empty() {
        return Err(ExecError::InvalidArgv("program name is empty".to_string()));
    }
    if argv.iter().any(|part| part.contains('\0')) {
        return Err(ExecError::InvalidArgv(
            "argv contains interior NUL byte".to_string(),
        ));
    }
    let leaf = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if is_disallowed_shell(leaf) {
        return Err(ExecError::InvalidArgv(format!(
            "shell interpreter `{leaf}` is disallowed; use direct argv execution"
        )));
    }
    Ok((trimmed, args))
}

fn is_disallowed_shell(binary_leaf: &str) -> bool {
    matches!(
        binary_leaf.to_ascii_lowercase().as_str(),
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "cmd" | "cmd.exe"
    )
}

pub(super) fn configure_command(
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    piped: bool,
) -> Command {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    if piped {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    } else {
        command.stdout(Stdio::null()).stderr(Stdio::null());
    }
    for &(k, v) in envs {
        command.env(k, v);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

fn spawn_bounded_reader<R: Read + Send + 'static>(
    stream: Option<R>,
) -> Option<std::thread::JoinHandle<(String, bool)>> {
    let mut stream = stream?;
    std::thread::Builder::new()
        .name("spark-sys-io".to_string())
        .spawn(move || {
            let mut buf = Vec::with_capacity(512);
            let limit = (MAX_CAPTURE_BYTES + 1) as u64;
            let _ = (&mut stream).take(limit).read_to_end(&mut buf);
            let truncated = buf.len() > MAX_CAPTURE_BYTES;
            if truncated {
                buf.truncate(MAX_CAPTURE_BYTES);
                let mut scratch = [0_u8; 8 * 1024];
                let mut discarded = 0_usize;
                while discarded < MAX_PIPE_DISCARD_BYTES {
                    match stream.read(&mut scratch) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => discarded = discarded.saturating_add(n),
                    }
                }
            }
            (String::from_utf8_lossy(&buf).into_owned(), truncated)
        })
        .ok()
}

fn join_reader(handle: Option<std::thread::JoinHandle<(String, bool)>>) -> (String, bool) {
    handle
        .and_then(|h| h.join().ok())
        .unwrap_or_else(|| (String::new(), false))
}

/// Runs a direct `argv` command synchronously with kill-on-drop, bounded timeout,
/// and 16 KiB stdout/stderr capture.
pub(super) fn run_argv_bounded(
    argv: &[&str],
    timeout: Duration,
    envs: &[(&str, &str)],
) -> Result<BoundedOutput, ExecError> {
    let (program, args) = validate_argv(argv)?;
    let mut command = configure_command(program, args, envs, true);
    let mut child = command.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ExecError::Unavailable {
                program: program.to_string(),
                detail: err.to_string(),
            }
        } else {
            ExecError::SpawnFailed {
                program: program.to_string(),
                detail: err.to_string(),
            }
        }
    })?;
    let out_reader = spawn_bounded_reader(child.stdout.take());
    let err_reader = spawn_bounded_reader(child.stderr.take());
    let mut guard = ChildKillGuard::new(child);
    let status = wait_until_deadline(&mut guard, program, timeout)?;
    let (stdout, stdout_truncated) = join_reader(out_reader);
    let (stderr, stderr_truncated) = join_reader(err_reader);
    if !status.success() {
        return Err(ExecError::NonZeroExit {
            program: program.to_string(),
            code: status.code(),
            stderr,
        });
    }
    Ok(BoundedOutput {
        status: status.code(),
        success: true,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
    })
}

fn wait_until_deadline(
    guard: &mut ChildKillGuard,
    program: &str,
    timeout: Duration,
) -> Result<ExitStatus, ExecError> {
    let start = Instant::now();
    let mut sleep_ms = 1_u64;
    loop {
        match guard.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(err) => {
                return Err(ExecError::SpawnFailed {
                    program: program.to_string(),
                    detail: err.to_string(),
                });
            }
        }
        let elapsed = start.elapsed();
        if elapsed >= timeout {
            return Err(ExecError::TimedOut {
                program: program.to_string(),
                timeout,
            });
        }
        let remaining = timeout.saturating_sub(elapsed);
        std::thread::sleep(Duration::from_millis(sleep_ms).min(remaining));
        sleep_ms = (sleep_ms * 2).min(12);
    }
}

/// Runs a fallback chain synchronously (returning on the first `argv` that exits 0).
#[cfg(test)]
pub(super) fn run_fallbacks_sync(
    candidates: &[&[&str]],
    timeout: Duration,
    envs: &[(&str, &str)],
) -> Result<BoundedOutput, ExecError> {
    for &argv in candidates {
        validate_argv(argv)?;
    }
    let mut last_err: Option<ExecError> = None;
    for &argv in candidates {
        match run_argv_bounded(argv, timeout, envs) {
            Ok(out) => return Ok(out),
            Err(err) => last_err = Some(err),
        }
    }
    Err(last_err.unwrap_or_else(|| ExecError::InvalidArgv("no candidates".to_string())))
}

/// Spawns the first available direct-`argv` binary from `candidates` and supervises
/// remaining fallbacks + bounded timeout on a background reaper thread.
pub(super) fn spawn_supervised_fallbacks(
    candidates: &'static [&'static [&'static str]],
    timeout: Duration,
    gui_lifetime: bool,
) -> Result<(), ExecError> {
    for &argv in candidates {
        validate_argv(argv)?;
    }
    let mut last_unavailable: Option<ExecError> = None;
    for (idx, &argv) in candidates.iter().enumerate() {
        let (program, args) = validate_argv(argv)?;
        let mut cmd = configure_command(program, args, &[], !gui_lifetime);
        match cmd.spawn() {
            Ok(mut child) => {
                let err_reader = if gui_lifetime {
                    None
                } else {
                    spawn_bounded_reader(child.stderr.take())
                };
                let out_reader = if gui_lifetime {
                    None
                } else {
                    spawn_bounded_reader(child.stdout.take())
                };
                let remaining = &candidates[idx + 1..];
                let prog_name = program.to_string();
                std::thread::Builder::new()
                    .name("spark-system".to_string())
                    .spawn(move || {
                        let mut guard = ChildKillGuard::new(child);
                        if gui_lifetime {
                            guard.detach_without_kill();
                            let _ = guard.child.wait();
                            return;
                        }
                        let ok = wait_until_deadline(&mut guard, &prog_name, timeout)
                            .is_ok_and(|s| s.success());
                        drop(guard);
                        let _ = join_reader(out_reader);
                        let _ = join_reader(err_reader);
                        if !ok {
                            for &fallback in remaining {
                                if run_argv_bounded(fallback, timeout, &[]).is_ok() {
                                    break;
                                }
                            }
                        }
                    })
                    .map_err(|err| ExecError::SpawnFailed {
                        program: program.to_string(),
                        detail: format!("failed to spawn supervisor thread: {err}"),
                    })?;
                return Ok(());
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                last_unavailable = Some(ExecError::Unavailable {
                    program: program.to_string(),
                    detail: err.to_string(),
                });
            }
            Err(err) => {
                return Err(ExecError::SpawnFailed {
                    program: program.to_string(),
                    detail: err.to_string(),
                });
            }
        }
    }
    Err(last_unavailable.unwrap_or_else(|| ExecError::InvalidArgv("no candidates".to_string())))
}
