use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use draki_plugin_updater::UpdaterError;

use super::package::LaunchRequest;

/// Accepts a single path segment and rejects traversal or separator characters.
pub fn sanitize_artifact_filename(name: &str) -> Result<String, UpdaterError> {
    let trimmed = name.trim();
    let unsafe_name = trimmed.is_empty()
        || trimmed == "."
        || trimmed == ".."
        || trimmed.len() > 180
        || trimmed.contains("..")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.chars().any(char::is_control);
    if unsafe_name {
        return Err(unsafe_filename(name));
    }
    Ok(trimmed.to_owned())
}

pub(in crate::updater) fn artifact_filename(raw_url: &str) -> Result<String, UpdaterError> {
    let path = release_path(raw_url);
    let decoded = percent_decode(&path);
    let traverses = decoded.chars().any(char::is_control)
        || decoded.contains('\\')
        || decoded
            .split('/')
            .any(|segment| segment == ".." || segment.contains(".."));
    if traverses {
        return Err(unsafe_filename(raw_url));
    }
    let name = decoded
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or("");
    sanitize_artifact_filename(name).map_err(|_| unsafe_filename(raw_url))
}

pub(in crate::updater) fn release_path(raw: &str) -> String {
    let without_suffix = raw.split(['?', '#']).next().unwrap_or(raw);
    let Some(rest) = without_suffix.split("://").nth(1) else {
        return without_suffix.to_owned();
    };
    match rest.find('/') {
        Some(index) => rest[index..].to_owned(),
        None => String::new(),
    }
}

pub(in crate::updater) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push((high << 4) | low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(in crate::updater) fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(in crate::updater) fn unsafe_filename(raw: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!("refusing unsafe update filename `{raw}`"))
}

pub(in crate::updater) fn install_io(err: std::io::Error) -> UpdaterError {
    UpdaterError::InstallFailed(err.to_string())
}

pub(in crate::updater) fn ensure_not_symlink(path: &Path) -> Result<(), UpdaterError> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlinked update path `{}`",
            path.display()
        )));
    }
    Ok(())
}

pub(in crate::updater) fn ensure_regular_non_symlink_file(path: &Path) -> Result<(), UpdaterError> {
    let meta = fs::symlink_metadata(path).map_err(install_io)?;
    if meta.file_type().is_symlink() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlinked binary or package path `{}`",
            path.display()
        )));
    }
    if !meta.file_type().is_file() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing non-regular package path `{}`",
            path.display()
        )));
    }
    Ok(())
}

pub(in crate::updater) fn write_atomic(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, UpdaterError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    ensure_not_symlink(dir)?;
    fs::create_dir_all(dir).map_err(install_io)?;
    let dir_meta = fs::symlink_metadata(dir).map_err(install_io)?;
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing invalid update directory `{}`",
            dir.display()
        )));
    }
    let dest = dir.join(file_name);
    if let Ok(dest_meta) = fs::symlink_metadata(&dest) {
        if dest_meta.file_type().is_symlink() {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing symlinked target path `{}`",
                dest.display()
            )));
        }
        if dest_meta.file_type().is_dir() {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing directory target path `{}`",
                dest.display()
            )));
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{file_name}.{}.{nanos:x}.{seq:x}.tmp",
        std::process::id()
    ));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(install_io(err));
    }
    Ok(dest)
}

pub(in crate::updater) fn make_executable(path: &Path) -> Result<(), UpdaterError> {
    ensure_regular_non_symlink_file(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::symlink_metadata(path)
            .map_err(install_io)?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(install_io)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        Ok(())
    }
}

pub(in crate::updater) fn spawn_launch(plan: &LaunchRequest) -> Result<(), UpdaterError> {
    let mut child = std::process::Command::new(&plan.program)
        .args(&plan.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to launch {}: {err}", plan.program))
        })?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(in crate::updater) fn is_orphaned_staging_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(".spark-app-stage")
        || lower.starts_with(".spark-app-backup")
        || lower.ends_with(".tmp")
        || lower.ends_with(".pending")
        || lower.starts_with(".pending-")
        || lower.starts_with(".tmp-")
}

pub(in crate::updater) fn sweep_orphaned_entries_in_dir(dir: &Path, only_app_swap_prefixes: bool) {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let matches = if only_app_swap_prefixes {
            let lower = name.to_ascii_lowercase();
            lower.starts_with(".spark-app-stage") || lower.starts_with(".spark-app-backup")
        } else {
            is_orphaned_staging_name(name)
        };
        if matches {
            remove_staging_path(&entry.path());
        }
    }
}

/// Cleans up orphaned `.pending`, `.tmp`, `.spark-app-stage*`, and
/// `.spark-app-backup*` staging artifacts under `updates_root` on startup.
pub(in crate::updater) fn cleanup_orphaned_staging(updates_root: &Path) {
    let Ok(root_meta) = fs::symlink_metadata(updates_root) else {
        return;
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return;
    }
    sweep_orphaned_entries_in_dir(updates_root, false);
    let Ok(entries) = fs::read_dir(updates_root) else {
        return;
    };
    for entry in entries.flatten() {
        let sub_path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&sub_path) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            continue;
        }
        sweep_orphaned_entries_in_dir(&sub_path, false);
        let is_baseline = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name == "baseline");
        if !is_baseline
            && fs::read_dir(&sub_path)
                .ok()
                .is_some_and(|mut iter| iter.next().is_none())
        {
            let _ = fs::remove_dir(&sub_path);
        }
    }
}

fn remove_staging_path(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}
