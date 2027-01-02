use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;

use draki_plugin_updater::UpdaterError;

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::updater) enum MacosSigningRequirement {
    Unsigned,
    AdHoc,
    Designated(String),
}

/// Validates every tar entry in a macOS `.app.tar.gz` archive before extraction,
/// rejecting traversal (`..`), absolute paths, backslashes, control characters,
/// sibling root entries, or bundles missing `<Name>.app/Contents/Info.plist`.
pub fn validate_macos_app_archive_entries<I, S>(entries: I) -> Result<String, UpdaterError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut bundle_root: Option<String> = None;
    let mut saw_info_plist = false;
    let mut entry_count = 0usize;

    for raw_entry in entries {
        let line = raw_entry.as_ref().trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        entry_count += 1;
        if line.starts_with('/')
            || line.contains('\\')
            || line.contains(':')
            || line.chars().any(char::is_control)
        {
            return Err(invalid_archive_entry(line));
        }

        let trimmed = line.trim_end_matches('/');
        if trimmed.is_empty() {
            return Err(invalid_archive_entry(line));
        }
        let segments: Vec<&str> = trimmed.split('/').collect();
        if segments
            .iter()
            .any(|seg| seg.is_empty() || *seg == "." || *seg == "..")
        {
            return Err(invalid_archive_entry(line));
        }

        let root = segments[0];
        if !is_valid_app_bundle_name(root) {
            return Err(UpdaterError::InstallFailed(format!(
                "macOS archive entry `{line}` is outside a top-level .app bundle"
            )));
        }
        match &bundle_root {
            Some(expected) if expected != root => {
                return Err(UpdaterError::InstallFailed(format!(
                    "macOS archive contains multiple top-level bundles (`{expected}` and `{root}`)"
                )));
            }
            None => bundle_root = Some(root.to_owned()),
            Some(_) => {}
        }

        if segments.len() == 3 && segments[1] == "Contents" && segments[2] == "Info.plist" {
            saw_info_plist = true;
        }
    }

    if entry_count == 0 {
        return Err(UpdaterError::InstallFailed(
            "macOS .app.tar.gz archive is empty".to_owned(),
        ));
    }
    let Some(root) = bundle_root else {
        return Err(UpdaterError::InstallFailed(
            "macOS .app.tar.gz archive has no .app root".to_owned(),
        ));
    };
    if !saw_info_plist {
        return Err(UpdaterError::InstallFailed(format!(
            "macOS archive `{root}` is missing Contents/Info.plist"
        )));
    }
    Ok(root)
}

pub(in crate::updater) fn is_valid_app_bundle_name(name: &str) -> bool {
    name.len() > 4
        && !name.starts_with('.')
        && Path::new(name)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

fn invalid_archive_entry(entry: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!("refusing unsafe macOS archive entry `{entry}`"))
}

/// Locates `<Bundle>.app` when `exe_path` is `<Bundle>.app/Contents/MacOS/<bin>`.
pub(in crate::updater) fn resolve_running_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    let macos_dir = exe_path.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_dir = contents_dir.parent()?;
    let app_name = app_dir.file_name()?.to_str()?;
    is_valid_app_bundle_name(app_name).then(|| app_dir.to_path_buf())
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(in crate::updater) fn parse_designated_requirement(
    stdout: &str,
    stderr: &str,
) -> Result<MacosSigningRequirement, UpdaterError> {
    if stderr.contains("code object is not signed at all") {
        return Ok(MacosSigningRequirement::Unsigned);
    }
    for line in stdout.lines().chain(stderr.lines()) {
        let trimmed = line.trim();
        let without_hash = trimmed.strip_prefix('#').map_or(trimmed, str::trim_start);
        let Some(rest) = without_hash.strip_prefix("designated") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(requirement) = rest.strip_prefix("=>").map(str::trim) else {
            continue;
        };
        if requirement.is_empty() {
            continue;
        }
        if is_adhoc_cdhash_requirement(requirement) {
            return Ok(MacosSigningRequirement::AdHoc);
        }
        return Ok(MacosSigningRequirement::Designated(requirement.to_owned()));
    }
    Err(UpdaterError::InstallFailed(format!(
        "failed to extract macOS codesign designated requirement: {}",
        stderr.trim()
    )))
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn is_adhoc_cdhash_requirement(requirement: &str) -> bool {
    requirement.split(" or ").all(|clause| {
        let Some(hex_quoted) = clause.trim().strip_prefix("cdhash ") else {
            return false;
        };
        let Some(hex) = hex_quoted
            .trim()
            .strip_prefix("H\"")
            .and_then(|s| s.strip_suffix('"'))
        else {
            return false;
        };
        !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

#[cfg(target_os = "macos")]
pub(in crate::updater) fn verify_codesign_if_needed(
    current_app: &Path,
    staged_app: &Path,
) -> Result<(), UpdaterError> {
    if !current_app.exists() {
        return Ok(());
    }
    let inspect = Command::new("/usr/bin/codesign")
        .args(["-d", "-r", "-"])
        .arg(current_app)
        .output()
        .map_err(|err| UpdaterError::InstallFailed(format!("failed to run codesign: {err}")))?;
    let requirement = parse_designated_requirement(
        &String::from_utf8_lossy(&inspect.stdout),
        &String::from_utf8_lossy(&inspect.stderr),
    )?;
    if matches!(requirement, MacosSigningRequirement::Unsigned) {
        return Ok(());
    }
    let deep = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(staged_app)
        .output()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to verify bundle signature: {err}"))
        })?;
    if !deep.status.success() {
        return Err(UpdaterError::InstallFailed(format!(
            "macOS codesign verification failed: {}",
            String::from_utf8_lossy(&deep.stderr).trim()
        )));
    }
    if let MacosSigningRequirement::Designated(designated) = requirement {
        let designated_check = Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "-R", &designated])
            .arg(staged_app)
            .output()
            .map_err(|err| {
                UpdaterError::InstallFailed(format!(
                    "failed to verify designated requirement: {err}"
                ))
            })?;
        if !designated_check.status.success() {
            return Err(UpdaterError::InstallFailed(format!(
                "macOS designated requirement mismatch: {}",
                String::from_utf8_lossy(&designated_check.stderr).trim()
            )));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(in crate::updater) fn verify_codesign_if_needed(
    _current_app: &Path,
    _staged_app: &Path,
) -> Result<(), UpdaterError> {
    Ok(())
}
