use std::fs;
use std::path::{Path, PathBuf};

use draki_plugin_updater::UpdaterError;

use super::archive_guard::{ArchiveLimits, validate_link_target};
use super::fs_util::install_io;

/// Refuses symlinked `.app` bundles, non-directory targets, or symlinked
/// binaries inside `Contents/MacOS` before an in-place swap.
pub(in crate::updater) fn validate_existing_target_app(
    dest_app: &Path,
) -> Result<(), UpdaterError> {
    let Ok(meta) = fs::symlink_metadata(dest_app) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlinked target .app bundle `{}`",
            dest_app.display()
        )));
    }
    if !meta.file_type().is_dir() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing non-directory target .app path `{}`",
            dest_app.display()
        )));
    }
    let contents = dest_app.join("Contents");
    if let Ok(contents_meta) = fs::symlink_metadata(&contents)
        && contents_meta.file_type().is_symlink()
    {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlinked target Contents directory `{}`",
            contents.display()
        )));
    }
    verify_macos_exec_dir_non_symlink(&contents.join("MacOS"))
}

pub(in crate::updater) fn verify_macos_exec_dir_non_symlink(
    macos_dir: &Path,
) -> Result<(), UpdaterError> {
    let Ok(macos_meta) = fs::symlink_metadata(macos_dir) else {
        return Ok(());
    };
    if macos_meta.file_type().is_symlink() || !macos_meta.file_type().is_dir() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlinked or non-directory MacOS binary path `{}`",
            macos_dir.display()
        )));
    }
    for entry in fs::read_dir(macos_dir).map_err(install_io)? {
        let entry = entry.map_err(install_io)?;
        let bin_path = entry.path();
        let meta = fs::symlink_metadata(&bin_path).map_err(install_io)?;
        if meta.file_type().is_symlink() {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing symlinked executable `{}` inside MacOS bundle",
                bin_path.display()
            )));
        }
    }
    Ok(())
}

pub(in crate::updater) fn verify_extracted_bundle_tree(
    stage_dir: &Path,
    bundle_name: &str,
) -> Result<PathBuf, UpdaterError> {
    verify_extracted_bundle_tree_with_limits(stage_dir, bundle_name, ArchiveLimits::DEFAULT)
}

pub(in crate::updater) fn verify_extracted_bundle_tree_with_limits(
    stage_dir: &Path,
    bundle_name: &str,
    limits: ArchiveLimits,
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
    let contents_dir = bundle_path.join("Contents");
    let contents_meta = fs::symlink_metadata(&contents_dir).map_err(|_| {
        UpdaterError::InstallFailed("extracted .app is missing Contents directory".to_owned())
    })?;
    if contents_meta.file_type().is_symlink() || !contents_meta.file_type().is_dir() {
        return Err(UpdaterError::InstallFailed(
            "extracted Contents must be a real directory".to_owned(),
        ));
    }
    let plist_meta = fs::symlink_metadata(contents_dir.join("Info.plist")).map_err(|_| {
        UpdaterError::InstallFailed("extracted .app is missing Contents/Info.plist".to_owned())
    })?;
    if plist_meta.file_type().is_symlink() || !plist_meta.file_type().is_file() {
        return Err(UpdaterError::InstallFailed(
            "extracted Contents/Info.plist must be a regular file".to_owned(),
        ));
    }
    verify_macos_exec_dir_non_symlink(&contents_dir.join("MacOS"))?;

    let canonical_root = fs::canonicalize(&bundle_path).map_err(install_io)?;
    let mut walk = BundleWalkState {
        canonical_root,
        limits,
        entries_seen: 0,
        total_bytes: 0,
    };
    walk_extracted_bundle(&mut walk, &bundle_path, Path::new(bundle_name))?;
    Ok(bundle_path)
}

struct BundleWalkState {
    canonical_root: PathBuf,
    limits: ArchiveLimits,
    entries_seen: usize,
    total_bytes: u64,
}

fn walk_extracted_bundle(
    state: &mut BundleWalkState,
    current: &Path,
    rel_from_top: &Path,
) -> Result<(), UpdaterError> {
    for entry in fs::read_dir(current).map_err(install_io)? {
        let entry = entry.map_err(install_io)?;
        state.entries_seen += 1;
        if state.entries_seen > state.limits.max_entries {
            return Err(UpdaterError::InstallFailed(format!(
                "extracted macOS bundle exceeds maximum allowed {} entries",
                state.limits.max_entries
            )));
        }

        let path = entry.path();
        let child_rel = rel_from_top.join(entry.file_name());
        let meta = fs::symlink_metadata(&path).map_err(install_io)?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            let target = fs::read_link(&path).map_err(install_io)?;
            validate_link_target(&child_rel, &target, false, true)?;
            if let Ok(resolved) = fs::canonicalize(&path)
                && (!resolved.starts_with(&state.canonical_root)
                    || resolved == state.canonical_root)
            {
                return Err(UpdaterError::InstallFailed(format!(
                    "extracted symlink `{}` resolves outside macOS bundle root",
                    child_rel.display()
                )));
            }
        } else if file_type.is_dir() {
            walk_extracted_bundle(state, &path, &child_rel)?;
        } else if file_type.is_file() {
            let file_len = meta.len();
            if file_len > state.limits.max_single_file_bytes {
                return Err(UpdaterError::InstallFailed(format!(
                    "extracted file `{}` of {file_len} bytes exceeds limit {}",
                    child_rel.display(),
                    state.limits.max_single_file_bytes
                )));
            }
            state.total_bytes = state.total_bytes.saturating_add(file_len);
            if state.total_bytes > state.limits.max_total_bytes {
                return Err(UpdaterError::InstallFailed(format!(
                    "extracted macOS bundle exceeds maximum allowed {} bytes",
                    state.limits.max_total_bytes
                )));
            }
        } else {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing special file `{}` inside macOS bundle",
                path.display()
            )));
        }
    }
    Ok(())
}
