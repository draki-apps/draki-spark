use std::path::{Path, PathBuf};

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
    if let Some(cwd) = &req.cwd
        && (cwd.as_os_str().is_empty() || !cwd.is_dir())
    {
        anyhow::bail!("working directory does not exist");
    }
    Ok(())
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
        .min(MAX_OUTPUT_BYTES)
}

fn ensure_bare(program: &str) -> anyhow::Result<()> {
    if program.is_empty() {
        anyhow::bail!("program is empty");
    }
    if program.as_bytes().contains(&0) || program.chars().any(|ch| ch.is_control()) {
        anyhow::bail!("program contains a NUL byte");
    }
    if program.contains('/') || program.contains('\\') || program == "." || program == ".." {
        anyhow::bail!("program must be a bare command name");
    }
    Ok(())
}

fn is_shell(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    SHELLS.iter().any(|shell| shell.eq_ignore_ascii_case(name))
}

fn is_allowlisted(policy: &ExecPolicy, program: &str) -> bool {
    policy
        .allowed_commands
        .iter()
        .any(|allowed| allowed == program)
}

pub(crate) fn resolve_program(policy: &ExecPolicy, program: &str) -> anyhow::Result<PathBuf> {
    let mut dirs = policy.extra_dirs.clone();
    if let Ok(exe) = std::env::current_exe() {
        dirs.extend(bundled_bin_dirs_for_exe(&exe));
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.extend(fallback_dirs());
    for dir in dirs {
        for name in candidate_names(program) {
            let candidate = dir.join(&name);
            if is_executable(&candidate) && basename_matches(&candidate, program) {
                return Ok(candidate);
            }
        }
    }
    anyhow::bail!("command not found: {program}")
}

/// Package-manager bin dirs searched after `PATH`. A macOS app launched from Finder or launchd
/// inherits `/usr/bin:/bin:/usr/sbin:/sbin`, which misses Homebrew, MacPorts, and Nix tools such
/// as `tmux`. Only allowlisted bare names are ever resolved here.
fn fallback_dirs() -> Vec<PathBuf> {
    #[cfg(unix)]
    {
        let mut dirs: Vec<PathBuf> = [
            "/opt/homebrew/bin",
            "/usr/local/bin",
            "/opt/local/bin",
            "/run/current-system/sw/bin",
            "/nix/var/nix/profiles/default/bin",
            "/home/linuxbrew/.linuxbrew/bin",
            "/snap/bin",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        if let Some(user) = std::env::var_os("USER") {
            dirs.push(Path::new("/etc/profiles/per-user").join(user).join("bin"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            dirs.push(home.join(".nix-profile").join("bin"));
            dirs.push(home.join(".local").join("bin"));
        }
        dirs
    }
    #[cfg(not(unix))]
    {
        Vec::new()
    }
}

/// Candidate sidecar binary directories relative to the running Spark executable.
pub(crate) fn bundled_bin_dirs_for_exe(exe: &Path) -> Vec<PathBuf> {
    let Some(exe_dir) = exe.parent() else {
        return Vec::new();
    };
    let mut dirs = vec![exe_dir.join("bin")];
    if let Some(parent) = exe_dir.parent() {
        dirs.push(parent.join("Resources").join("bin"));
        dirs.push(parent.join("share").join("spark").join("bin"));
    }
    dirs.push(exe_dir.to_path_buf());
    dirs
}

fn basename_matches(path: &Path, program: &str) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name == program {
        return true;
    }
    #[cfg(windows)]
    {
        name.eq_ignore_ascii_case(&format!("{program}.exe"))
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        false
    }
}

fn candidate_names(program: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        let mut names = vec![program.to_owned()];
        if !program.to_ascii_lowercase().ends_with(".exe") {
            names.push(format!("{program}.exe"));
        }
        names
    }
    #[cfg(not(windows))]
    {
        vec![program.to_owned()]
    }
}

fn is_executable(path: &Path) -> bool {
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
