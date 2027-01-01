use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use draki_plugin_updater::UpdaterError;

use super::fs_util::install_io;
use super::macos_bundle::{
    resolve_running_macos_app_bundle, validate_macos_app_archive_entries, verify_codesign_if_needed,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::updater) enum MacosInstallOutcome {
    SwappedInPlace(PathBuf),
    ExtractedToCache(PathBuf),
}

pub(in crate::updater) fn install_macos_app_archive(
    archive_path: &Path,
    version_dir: &Path,
    target_app_override: Option<&Path>,
    dry_run: bool,
) -> Result<MacosInstallOutcome, UpdaterError> {
    let tar_bin = tar_binary();
    let listing = Command::new(tar_bin)
        .arg("-tzf")
        .arg(archive_path)
        .output()
        .map_err(|err| UpdaterError::InstallFailed(format!("failed to invoke tar -tzf: {err}")))?;
    if !listing.status.success() {
        let stderr = String::from_utf8_lossy(&listing.stderr);
        return Err(UpdaterError::InstallFailed(format!(
            "failed to list macOS .app.tar.gz entries: {}",
            stderr.trim()
        )));
    }
    let listing_text = std::str::from_utf8(&listing.stdout).map_err(|_| {
        UpdaterError::InstallFailed("macOS .app.tar.gz contains non-UTF-8 entry paths".to_owned())
    })?;
    let bundle_name = validate_macos_app_archive_entries(listing_text.lines())?;

    let (dest_app, in_place) =
        resolve_target_app_destination(version_dir, &bundle_name, target_app_override, dry_run);
    let dest_parent = dest_app
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(version_dir);
    fs::create_dir_all(dest_parent).map_err(install_io)?;

    let stage = TempDirGuard::create_in(dest_parent, ".spark-app-stage")
        .or_else(|_| TempDirGuard::create_in(version_dir, ".spark-app-stage"))?;
    let extract = Command::new(tar_bin)
        .arg("-xzf")
        .arg(archive_path)
        .arg("-o")
        .arg("-C")
        .arg(stage.path())
        .output()
        .map_err(|err| UpdaterError::InstallFailed(format!("failed to invoke tar -xzf: {err}")))?;
    if !extract.status.success() {
        let stderr = String::from_utf8_lossy(&extract.stderr);
        return Err(UpdaterError::InstallFailed(format!(
            "failed to extract macOS .app.tar.gz: {}",
            stderr.trim()
        )));
    }

    let staged_app = verify_extracted_bundle_tree(stage.path(), &bundle_name)?;
    verify_codesign_if_needed(&dest_app, &staged_app)?;
    atomic_swap_app_bundle(&staged_app, &dest_app, dest_parent)?;

    if !dry_run && Path::new("/usr/bin/touch").exists() {
        let _ = Command::new("/usr/bin/touch").arg(&dest_app).status();
    }

    if in_place {
        Ok(MacosInstallOutcome::SwappedInPlace(dest_app))
    } else {
        Ok(MacosInstallOutcome::ExtractedToCache(dest_app))
    }
}

fn resolve_target_app_destination(
    version_dir: &Path,
    bundle_name: &str,
    target_app_override: Option<&Path>,
    dry_run: bool,
) -> (PathBuf, bool) {
    if let Some(override_app) = target_app_override {
        return (override_app.to_path_buf(), true);
    }
    if !dry_run
        && let Ok(exe) = std::env::current_exe()
        && let Some(running_app) = resolve_running_macos_app_bundle(&exe)
    {
        return (running_app, true);
    }
    (version_dir.join(bundle_name), false)
}

fn verify_extracted_bundle_tree(
    stage_dir: &Path,
    bundle_name: &str,
) -> Result<PathBuf, UpdaterError> {
    let mut top_entries = Vec::new();
    for entry in fs::read_dir(stage_dir).map_err(install_io)? {
        let entry = entry.map_err(install_io)?;
        top_entries.push(entry.file_name());
    }
    if top_entries.len() != 1 || top_entries[0].to_str() != Some(bundle_name) {
        return Err(UpdaterError::InstallFailed(format!(
            "extracted archive root did not match single bundle `{bundle_name}`"
        )));
    }
    let bundle_path = stage_dir.join(bundle_name);
    let root_meta = fs::symlink_metadata(&bundle_path).map_err(install_io)?;
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err(UpdaterError::InstallFailed(
            "extracted .app root is not a real directory".to_owned(),
        ));
    }
    let plist_meta = fs::symlink_metadata(bundle_path.join("Contents").join("Info.plist"))
        .map_err(|_| {
            UpdaterError::InstallFailed("extracted .app is missing Contents/Info.plist".to_owned())
        })?;
    if plist_meta.file_type().is_symlink() || !plist_meta.file_type().is_file() {
        return Err(UpdaterError::InstallFailed(
            "extracted Contents/Info.plist must be a regular file".to_owned(),
        ));
    }
    verify_directory_symlinks(&bundle_path, &bundle_path)?;
    Ok(bundle_path)
}

fn verify_directory_symlinks(bundle_root: &Path, current: &Path) -> Result<(), UpdaterError> {
    for entry in fs::read_dir(current).map_err(install_io)? {
        let entry = entry.map_err(install_io)?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(install_io)?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            let target = fs::read_link(&path).map_err(install_io)?;
            ensure_symlink_stays_inside_bundle(bundle_root, &path, &target)?;
        } else if file_type.is_dir() {
            verify_directory_symlinks(bundle_root, &path)?;
        } else if !file_type.is_file() {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing special file `{}` inside macOS bundle",
                path.display()
            )));
        }
    }
    Ok(())
}

fn ensure_symlink_stays_inside_bundle(
    bundle_root: &Path,
    link_path: &Path,
    target: &Path,
) -> Result<(), UpdaterError> {
    let target_str = target.to_string_lossy();
    if target.is_absolute() || target_str.contains('\\') {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing unsafe symlink target `{}` in macOS bundle",
            target.display()
        )));
    }
    let rel_parent = link_path
        .parent()
        .and_then(|parent| parent.strip_prefix(bundle_root).ok())
        .ok_or_else(|| {
            UpdaterError::InstallFailed("symlink escaped macOS bundle root".to_owned())
        })?;
    let mut depth: Vec<std::ffi::OsString> = rel_parent
        .components()
        .filter_map(|comp| match comp {
            Component::Normal(seg) => Some(seg.to_os_string()),
            _ => None,
        })
        .collect();
    for comp in target.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => depth.push(seg.to_os_string()),
            Component::ParentDir => {
                if depth.pop().is_none() {
                    return Err(UpdaterError::InstallFailed(format!(
                        "refusing symlink `{}` escaping macOS bundle root",
                        target.display()
                    )));
                }
            }
            _ => {
                return Err(UpdaterError::InstallFailed(format!(
                    "refusing unsupported symlink component in `{}`",
                    target.display()
                )));
            }
        }
    }
    Ok(())
}

fn atomic_swap_app_bundle(
    staged_app: &Path,
    dest_app: &Path,
    parent_dir: &Path,
) -> Result<(), UpdaterError> {
    if !dest_app.exists() {
        return move_or_ditto(staged_app, dest_app);
    }
    let backup_guard = TempDirGuard::create_in(parent_dir, ".spark-app-backup")?;
    let backup_app = backup_guard.path().join("previous.app");
    fs::rename(dest_app, &backup_app).map_err(install_io)?;
    if let Err(err) = move_or_ditto(staged_app, dest_app) {
        let _ = fs::remove_dir_all(dest_app);
        let _ = fs::rename(&backup_app, dest_app);
        return Err(err);
    }
    Ok(())
}

fn move_or_ditto(source_app: &Path, dest_app: &Path) -> Result<(), UpdaterError> {
    match fs::rename(source_app, dest_app) {
        Ok(()) => Ok(()),
        Err(err)
            if err.kind() == std::io::ErrorKind::CrossesDevices
                && Path::new("/usr/bin/ditto").exists() =>
        {
            let output = Command::new("/usr/bin/ditto")
                .arg(source_app)
                .arg(dest_app)
                .output()
                .map_err(install_io)?;
            if !output.status.success() {
                return Err(UpdaterError::InstallFailed(format!(
                    "ditto copy failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                )));
            }
            Ok(())
        }
        Err(err) => Err(install_io(err)),
    }
}

fn tar_binary() -> &'static str {
    if Path::new("/usr/bin/tar").exists() {
        "/usr/bin/tar"
    } else {
        "tar"
    }
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn create_in(parent: &Path, prefix: &str) -> Result<Self, UpdaterError> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(parent).map_err(install_io)?;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!("{prefix}-{}-{nanos:x}-{seq}", std::process::id()));
        fs::create_dir(&path).map_err(install_io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
