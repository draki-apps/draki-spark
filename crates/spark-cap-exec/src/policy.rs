use std::path::{Path, PathBuf};

use crate::resolve::strip_windows_exec_ext;
use crate::{DEFAULT_OUTPUT_BYTES, DEFAULT_TIMEOUT_MS, MAX_OUTPUT_BYTES, MAX_TIMEOUT_MS};

const SHELLS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "cmd",
    "command",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
];

/// Commands a plugin is allowed to start, by basename.
#[derive(Debug, Clone)]
pub struct ExecPolicy {
    pub allowed_commands: Vec<String>,
    /// Directories searched before `PATH`.
    pub extra_dirs: Vec<PathBuf>,
}

impl ExecPolicy {
    pub fn new(allowed_commands: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            allowed_commands: allowed_commands.into_iter().map(Into::into).collect(),
            extra_dirs: Vec::new(),
        }
    }
}

/// One direct (non-shell) process start.
#[derive(Debug, Clone)]
pub struct ExecRequest {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub timeout_ms: Option<u64>,
    pub max_output_bytes: Option<usize>,
}

impl ExecRequest {
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            timeout_ms: None,
            max_output_bytes: None,
        }
    }

    pub fn arg(mut self, arg: impl Into<String>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args(mut self, args: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Appends `--` (if not already present) followed by positional operands so
    /// user-supplied values starting with `-` cannot be parsed as flags.
    pub fn positional_args(
        mut self,
        operands: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        let mut iter = operands.into_iter().peekable();
        if iter.peek().is_some() && !self.args.iter().any(|arg| arg == "--") {
            self.args.push("--".to_owned());
        }
        self.args.extend(iter.map(Into::into));
        self
    }

    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    pub fn timeout_ms(mut self, timeout_ms: u64) -> Self {
        self.timeout_ms = Some(timeout_ms);
        self
    }

    pub fn max_output_bytes(mut self, max_output_bytes: usize) -> Self {
        self.max_output_bytes = Some(max_output_bytes);
        self
    }
}

pub(crate) fn validate(policy: &ExecPolicy, req: &ExecRequest) -> anyhow::Result<()> {
    ensure_bare(&req.program)?;
    for arg in &req.args {
        if arg.as_bytes().contains(&0) {
            anyhow::bail!("argument contains a NUL byte");
        }
    }
    if !is_allowlisted(policy, &req.program) {
        if is_shell(&req.program) {
            anyhow::bail!("shell is not allowlisted");
        }
        anyhow::bail!("command is not allowlisted");
    }
    if let Some(cwd) = &req.cwd {
        if cwd.as_os_str().is_empty() || path_has_nul(cwd) {
            anyhow::bail!("working directory is invalid");
        }
        if !cwd.is_dir() {
            anyhow::bail!("working directory does not exist");
        }
    }
    Ok(())
}

/// Rejects newline characters when the resolved executable is a Windows batch
/// script (`.cmd` / `.bat`), preventing `cmd.exe` line-splitting injection.
pub(crate) fn validate_resolved_target(resolved: &Path, args: &[String]) -> anyhow::Result<()> {
    if is_windows_batch_script(resolved)
        && args
            .iter()
            .any(|arg| arg.contains('\r') || arg.contains('\n'))
    {
        anyhow::bail!("batch script argument must not contain CR or LF");
    }
    Ok(())
}

pub(crate) fn is_windows_batch_script(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"))
}

pub(crate) fn timeout_duration(timeout_ms: Option<u64>) -> std::time::Duration {
    let millis = timeout_ms
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .clamp(1, MAX_TIMEOUT_MS);
    std::time::Duration::from_millis(millis)
}

pub(crate) fn output_limit(max_output_bytes: Option<usize>) -> usize {
    max_output_bytes
        .unwrap_or(DEFAULT_OUTPUT_BYTES)
        .clamp(1, MAX_OUTPUT_BYTES)
}

fn ensure_bare(program: &str) -> anyhow::Result<()> {
    if program.is_empty() {
        anyhow::bail!("program is empty");
    }
    if program.as_bytes().contains(&0) {
        anyhow::bail!("program contains a NUL byte");
    }
    if program
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        anyhow::bail!("program contains control or whitespace characters");
    }
    if program.contains('/')
        || program.contains('\\')
        || program.contains(':')
        || program == "."
        || program == ".."
        || program.starts_with('-')
    {
        anyhow::bail!("program must be a bare command name");
    }
    Ok(())
}

pub(crate) fn is_shell(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let stem = strip_windows_exec_ext(name);
    SHELLS.iter().any(|shell| shell.eq_ignore_ascii_case(stem))
}

fn is_allowlisted(policy: &ExecPolicy, program: &str) -> bool {
    policy
        .allowed_commands
        .iter()
        .any(|allowed| allowed == program)
}

fn path_has_nul(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().contains(&0)
    }
    #[cfg(not(unix))]
    {
        path.to_str().is_some_and(|text| text.contains('\0'))
    }
}
