use std::path::{Path, PathBuf};

use crate::ExecPolicy;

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
            "/snap/bin",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect();
        if let Some(prefix) = std::env::var_os("HOMEBREW_PREFIX") {
            let brew_bin = PathBuf::from(prefix).join("bin");
            if !dirs.contains(&brew_bin) {
                dirs.push(brew_bin);
            }
        }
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

pub(crate) fn strip_windows_exec_ext(name: &str) -> &str {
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
mod resolve_win_tests {
    use std::ffi::OsStr;

    use super::*;
    use crate::policy::{is_shell, validate_resolved_target};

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

        let dir = crate::tests::tempfile_dir();
        for f in ["code", "code.cmd", "choco.bat", "tailscale.exe"] {
            std::fs::write(dir.join(f), b"stub").unwrap();
        }
        let find_win = |prog: &str| {
            windows_candidate_names(prog, &exts)
                .into_iter()
                .map(|n| dir.join(&n))
                .find(|p| p.is_file() && windows_basename_matches(p, prog, &exts))
        };
        assert_eq!(find_win("code"), Some(dir.join("code.cmd")));
        assert_eq!(find_win("choco"), Some(dir.join("choco.bat")));
        assert_eq!(find_win("tailscale"), Some(dir.join("tailscale.exe")));
        assert!(!windows_basename_matches(&dir.join("code"), "code", &exts));
        assert!(is_shell("cmd.exe") && is_shell("powershell.exe") && is_shell("pwsh.exe"));
        assert!(
            validate_resolved_target(Path::new("code.cmd"), &["a\nb".into()])
                .unwrap_err()
                .to_string()
                .contains("CR or LF")
        );
        assert!(
            validate_resolved_target(Path::new("choco.BAT"), &["a\rb".into()])
                .unwrap_err()
                .to_string()
                .contains("CR or LF")
        );
        assert!(validate_resolved_target(Path::new("rg.exe"), &["a\nb".into()]).is_ok());
    }
}
