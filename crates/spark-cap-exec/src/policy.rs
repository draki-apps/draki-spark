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
    let stem = strip_windows_exec_ext(name);
    SHELLS.iter().any(|shell| shell.eq_ignore_ascii_case(stem))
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
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        let pd = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(r"C:\ProgramData")));
        let pf = std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(r"C:\Program Files")));
        windows_fallback_dirs_from_env(
            local.as_deref(),
            profile.as_deref(),
            pd.as_deref(),
            pf.as_deref(),
        )
    }
}

#[cfg_attr(unix, allow(dead_code))]
pub(crate) fn windows_fallback_dirs_from_env(
    local_app_data: Option<&Path>,
    user_profile: Option<&Path>,
    program_data: Option<&Path>,
    program_files: Option<&Path>,
) -> Vec<PathBuf> {
    [
        local_app_data.map(|d| d.join("Microsoft").join("WindowsApps")),
        user_profile.map(|d| d.join("scoop").join("shims")),
        program_data.map(|d| d.join("chocolatey").join("bin")),
        local_app_data.map(|d| d.join("Programs").join("Microsoft VS Code").join("bin")),
        program_files.map(|d| d.join("Tailscale")),
    ]
    .into_iter()
    .flatten()
    .collect()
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

pub(crate) fn parse_pathext(raw: Option<&std::ffi::OsStr>) -> Vec<String> {
    let mut exts = Vec::new();
    if let Some(raw) = raw {
        for part in raw.to_string_lossy().split(';') {
            let t = part.trim().to_ascii_lowercase();
            if !t.is_empty() && t != "." {
                let norm = if t.starts_with('.') {
                    t
                } else {
                    format!(".{t}")
                };
                if !exts.contains(&norm) {
                    exts.push(norm);
                }
            }
        }
    }
    for req in [".exe", ".cmd", ".bat", ".com"] {
        if !exts.iter().any(|e| e == req) {
            exts.push(req.to_string());
        }
    }
    exts
}

pub(crate) fn windows_candidate_names(program: &str, pathext: &[String]) -> Vec<String> {
    let lower = program.to_ascii_lowercase();
    if pathext.iter().any(|ext| lower.ends_with(ext)) {
        return vec![program.to_owned()];
    }
    pathext
        .iter()
        .map(|ext| format!("{program}{ext}"))
        .collect()
}

pub(crate) fn windows_basename_matches(path: &Path, program: &str, pathext: &[String]) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let lower = program.to_ascii_lowercase();
    if pathext.iter().any(|ext| lower.ends_with(ext)) {
        return name.eq_ignore_ascii_case(program);
    }
    pathext
        .iter()
        .any(|ext| name.eq_ignore_ascii_case(&format!("{program}{ext}")))
}

fn strip_windows_exec_ext(name: &str) -> &str {
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        if name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

fn basename_matches(path: &Path, program: &str) -> bool {
    if cfg!(windows) {
        let exts = parse_pathext(std::env::var_os("PATHEXT").as_deref());
        windows_basename_matches(path, program, &exts)
    } else {
        path.file_name().and_then(|name| name.to_str()) == Some(program)
    }
}

fn candidate_names(program: &str) -> Vec<String> {
    if cfg!(windows) {
        let exts = parse_pathext(std::env::var_os("PATHEXT").as_deref());
        windows_candidate_names(program, &exts)
    } else {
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

#[cfg(test)]
mod policy_win_tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn windows_fallback_dirs_and_pathext_resolve_exe_cmd_bat() {
        let local = Path::new("/tmp/win/AppData/Local");
        let prof = Path::new("/tmp/win");
        let pd = Path::new("/tmp/win/ProgramData");
        let pf = Path::new("/tmp/win/Program Files");
        let dirs = windows_fallback_dirs_from_env(Some(local), Some(prof), Some(pd), Some(pf));
        assert_eq!(
            dirs,
            vec![
                local.join("Microsoft").join("WindowsApps"),
                prof.join("scoop").join("shims"),
                pd.join("chocolatey").join("bin"),
                local.join("Programs").join("Microsoft VS Code").join("bin"),
                pf.join("Tailscale"),
            ]
        );
        assert!(windows_fallback_dirs_from_env(None, None, None, None).is_empty());

        let exts = parse_pathext(None);
        assert_eq!(exts, vec![".exe", ".cmd", ".bat", ".com"]);
        assert_eq!(parse_pathext(Some(OsStr::new(".EXE;.CMD;BAT"))), exts);
        assert_eq!(
            windows_candidate_names("code", &exts),
            vec!["code.exe", "code.cmd", "code.bat", "code.com"]
        );
        assert_eq!(windows_candidate_names("rg.exe", &exts), vec!["rg.exe"]);

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("spark-pe-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["code", "code.cmd", "choco.bat", "tailscale.exe"] {
            std::fs::write(dir.join(f), b"stub").unwrap();
        }
        let find_win = |prog: &str| {
            windows_candidate_names(prog, &exts)
                .into_iter()
                .map(|n| dir.join(n))
                .find(|p| p.is_file() && windows_basename_matches(p, prog, &exts))
        };
        assert_eq!(find_win("code"), Some(dir.join("code.cmd")));
        assert_eq!(find_win("choco"), Some(dir.join("choco.bat")));
        assert_eq!(find_win("tailscale"), Some(dir.join("tailscale.exe")));
        assert!(!windows_basename_matches(&dir.join("code"), "code", &exts));
        assert!(is_shell("cmd.exe") && is_shell("powershell.exe") && is_shell("pwsh.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
