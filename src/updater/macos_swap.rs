use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use draki_plugin_updater::UpdaterError;

use super::archive_guard::{
    ArchiveLimits, MAX_ARCHIVE_LISTING_BYTES, copy_bounded, decompress_zstd_to_tar_bounded,
    is_zstd_archive_file,
};
use super::fs_util::{install_io, sweep_orphaned_entries_in_dir};
use super::macos_bundle::{
    resolve_running_macos_app_bundle, validate_macos_app_archive_entries, verify_codesign_if_needed,
};
use super::macos_verify::{validate_existing_target_app, verify_extracted_bundle_tree};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::updater) enum MacosInstallOutcome {
    SwappedInPlace(PathBuf),
    ExtractedToCache(PathBuf),
}

pub(in crate::updater) struct MacosSwapRequest<'a> {
    pub(in crate::updater) archive_path: &'a Path,
    pub(in crate::updater) version_dir: &'a Path,
    pub(in crate::updater) target_app_override: Option<&'a Path>,
    pub(in crate::updater) dry_run: bool,
}

pub(in crate::updater) fn install_macos_app_archive(
    request: MacosSwapRequest<'_>,
    post_swap_launch: impl FnOnce(&MacosInstallOutcome) -> Result<(), UpdaterError>,
) -> Result<MacosInstallOutcome, UpdaterError> {
    let tar_bin = tar_binary();
    let is_zstd = is_zstd_archive_file(request.archive_path)?;
    let mut zstd_stage = None;
    let (tar_source, list_flag, extract_flag) = if is_zstd {
        let guard = TempDirGuard::create_in(request.version_dir, ".spark-app-stage")?;
        let plain_tar = guard.path().join("payload.tar");
        decompress_zstd_to_tar_bounded(
            request.archive_path,
            &plain_tar,
            ArchiveLimits::DEFAULT.max_total_bytes,
        )?;
        zstd_stage = Some(guard);
        (plain_tar, "-tf", "-xf")
    } else {
        (request.archive_path.to_path_buf(), "-tzf", "-xzf")
    };

    let listing_text =
        list_tar_entries_bounded(tar_bin, list_flag, &tar_source, MAX_ARCHIVE_LISTING_BYTES)?;
    let bundle_name = validate_macos_app_archive_entries(listing_text.lines())?;

    let (dest_app, in_place) = resolve_target_app_destination(
        request.version_dir,
        &bundle_name,
        request.target_app_override,
        request.dry_run,
    )?;
    validate_existing_target_app(&dest_app)?;

    let dest_parent = dest_app
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(request.version_dir);
    fs::create_dir_all(dest_parent).map_err(install_io)?;
    if request.target_app_override.is_some() || !in_place {
        sweep_orphaned_entries_in_dir(dest_parent, true);
    }

    let stage = TempDirGuard::create_in(dest_parent, ".spark-app-stage")
        .or_else(|_| TempDirGuard::create_in(request.version_dir, ".spark-app-stage"))?;
    let extract = Command::new(tar_bin)
        .arg(extract_flag)
        .arg(&tar_source)
        .arg("-o")
        .arg("-C")
        .arg(stage.path())
        .output()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to invoke tar {extract_flag}: {err}"))
        })?;
    drop(zstd_stage);
    if !extract.status.success() {
        let stderr = String::from_utf8_lossy(&extract.stderr);
        return Err(UpdaterError::InstallFailed(format!(
            "failed to extract macOS .app archive: {}",
            stderr.trim()
        )));
    }

    let staged_app = verify_extracted_bundle_tree(stage.path(), &bundle_name)?;
    verify_codesign_if_needed(&dest_app, &staged_app)?;

    let mut swap_tx = SwapTransaction::swap(&staged_app, &dest_app, dest_parent)?;
    let outcome = if in_place {
        MacosInstallOutcome::SwappedInPlace(dest_app.clone())
    } else {
        MacosInstallOutcome::ExtractedToCache(dest_app.clone())
    };
    if let Err(err) = post_swap_launch(&outcome) {
        swap_tx.rollback()?;
        return Err(err);
    }
    swap_tx.commit();

    if !request.dry_run && Path::new("/usr/bin/touch").exists() {
        let _ = Command::new("/usr/bin/touch").arg(&dest_app).status();
    }
    Ok(outcome)
}

fn list_tar_entries_bounded(
    tar_bin: &str,
    list_flag: &str,
    archive_path: &Path,
    max_listing_bytes: u64,
) -> Result<String, UpdaterError> {
    let mut child = Command::new(tar_bin)
        .arg(list_flag)
        .arg(archive_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            UpdaterError::InstallFailed(format!("failed to invoke tar {list_flag}: {err}"))
        })?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| UpdaterError::InstallFailed("missing tar stdout pipe".to_owned()))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| UpdaterError::InstallFailed("missing tar stderr pipe".to_owned()))?;

    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stderr).take(64 * 1024).read_to_end(&mut buf);
        buf
    });

    let mut listing_bytes = Vec::new();
    let copy_res = copy_bounded(&mut stdout, &mut listing_bytes, max_listing_bytes);
    if let Err(err) = copy_res {
        let _ = child.kill();
        let _ = child.wait();
        let _ = stderr_handle.join();
        return Err(err);
    }

    let status = child.wait().map_err(install_io)?;
    let stderr_bytes = stderr_handle.join().unwrap_or_default();
    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr_bytes);
        return Err(UpdaterError::InstallFailed(format!(
            "failed to list macOS .app archive entries: {}",
            stderr_text.trim()
        )));
    }
    String::from_utf8(listing_bytes).map_err(|_| {
        UpdaterError::InstallFailed("macOS .app archive contains non-UTF-8 entry paths".to_owned())
    })
}

fn resolve_target_app_destination(
    version_dir: &Path,
    bundle_name: &str,
    target_app_override: Option<&Path>,
    dry_run: bool,
) -> Result<(PathBuf, bool), UpdaterError> {
    if let Some(override_app) = target_app_override {
        return Ok((override_app.to_path_buf(), true));
    }
    if !dry_run
        && let Ok(exe) = std::env::current_exe()
        && let Some(running_app) = resolve_running_macos_app_bundle(&exe)
    {
        if fs::symlink_metadata(&exe)
            .map(|meta| meta.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing symlinked running executable `{}`",
                exe.display()
            )));
        }
        return Ok((running_app, true));
    }
    Ok((version_dir.join(bundle_name), false))
}

struct SwapTransaction {
    dest_app: PathBuf,
    backup_guard: Option<TempDirGuard>,
    backup_app: Option<PathBuf>,
    committed: bool,
}

impl SwapTransaction {
    fn swap(staged_app: &Path, dest_app: &Path, parent_dir: &Path) -> Result<Self, UpdaterError> {
        let had_existing = fs::symlink_metadata(dest_app).is_ok();
        if !had_existing {
            move_or_ditto(staged_app, dest_app)?;
            return Ok(Self {
                dest_app: dest_app.to_path_buf(),
                backup_guard: None,
                backup_app: None,
                committed: false,
            });
        }
        let backup_guard = TempDirGuard::create_in(parent_dir, ".spark-app-backup")?;
        let backup_app = backup_guard.path().join("previous.app");
        fs::rename(dest_app, &backup_app).map_err(install_io)?;
        if let Err(err) = move_or_ditto(staged_app, dest_app) {
            let _ = fs::remove_dir_all(dest_app);
            let _ = move_or_ditto(&backup_app, dest_app);
            return Err(err);
        }
        Ok(Self {
            dest_app: dest_app.to_path_buf(),
            backup_guard: Some(backup_guard),
            backup_app: Some(backup_app),
            committed: false,
        })
    }

    fn commit(&mut self) {
        self.committed = true;
        self.backup_app = None;
        self.backup_guard = None;
    }

    fn rollback(&mut self) -> Result<(), UpdaterError> {
        if self.committed {
            return Ok(());
        }
        self.committed = true;
        if let (Some(guard), Some(backup_app)) = (self.backup_guard.take(), self.backup_app.take())
        {
            let failed_app = guard.path().join("failed.app");
            if fs::rename(&self.dest_app, &failed_app).is_err() {
                let _ = fs::remove_dir_all(&self.dest_app);
            }
            move_or_ditto(&backup_app, &self.dest_app)?;
        } else {
            let _ = fs::remove_dir_all(&self.dest_app);
        }
        Ok(())
    }
}

impl Drop for SwapTransaction {
    fn drop(&mut self) {
        if !self.committed {
            let _ = self.rollback();
        }
    }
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
