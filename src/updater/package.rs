use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use draki_plugin_updater::{AvailableUpdate, UpdateInstaller, UpdaterError};

use super::baseline::{BaselineCache, DefaultUpdatesRoot, resolve_default_updates_root};
use super::engine::lock_mutex;
pub use super::fs_util::sanitize_artifact_filename;
pub(in crate::updater) use super::fs_util::{
    artifact_filename, cleanup_orphaned_staging, ensure_not_symlink,
    ensure_regular_non_symlink_file, install_io, make_executable, spawn_launch,
    sweep_orphaned_entries_in_dir, unsafe_filename, write_atomic,
};
use super::macos_swap::{MacosInstallOutcome, MacosSwapRequest, install_macos_app_archive};

/// Recognized installer or self-update archive formats per host OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    MacosAppArchive,
    MacosAppBundle,
    MacosDiskImage,
    MacosInstallerPkg,
    WindowsExe,
    WindowsMsi,
    LinuxAppImage,
    LinuxDeb,
    LinuxRpm,
}

/// How a verified package should be opened. `program` and `args` are passed
/// straight to [`std::process::Command`] — there is no shell in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub program: String,
    pub args: Vec<String>,
    pub make_executable: bool,
}

type LaunchHook = Arc<dyn Fn(&LaunchRequest) -> Result<(), UpdaterError> + Send + Sync>;

/// Classifies `path` into a supported [`PackageFormat`] for `os`.
pub fn detect_package_format(path: &Path, os: &str) -> Result<PackageFormat, UpdaterError> {
    let raw_path = path.to_str().unwrap_or("");
    let name = raw_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|part| !part.is_empty())
        .or_else(|| path.file_name().and_then(|file| file.to_str()))
        .unwrap_or("");
    let lower_name = name.to_ascii_lowercase();
    if lower_name.is_empty() || lower_name.starts_with('.') {
        return Err(unsupported_package(path, os));
    }
    let ext = Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match os {
        "macos" => {
            let is_app_archive = [".app.tar.gz", ".app.tgz", ".app.tar.zst", ".app.tzst"]
                .iter()
                .any(|suffix| {
                    lower_name
                        .strip_suffix(suffix)
                        .is_some_and(|stem| !stem.is_empty())
                });
            if is_app_archive {
                return Ok(PackageFormat::MacosAppArchive);
            }
            match ext.as_str() {
                "app" => Ok(PackageFormat::MacosAppBundle),
                "dmg" => Ok(PackageFormat::MacosDiskImage),
                "pkg" => Ok(PackageFormat::MacosInstallerPkg),
                _ => Err(unsupported_package(path, os)),
            }
        }
        "windows" => match ext.as_str() {
            "exe" => Ok(PackageFormat::WindowsExe),
            "msi" => Ok(PackageFormat::WindowsMsi),
            _ => Err(unsupported_package(path, os)),
        },
        "linux" => match ext.as_str() {
            "appimage" => Ok(PackageFormat::LinuxAppImage),
            "deb" => Ok(PackageFormat::LinuxDeb),
            "rpm" => Ok(PackageFormat::LinuxRpm),
            _ => Err(unsupported_package(path, os)),
        },
        _ => Err(unsupported_package(path, os)),
    }
}

/// Chooses an installer command for `path` on `os` (`macos`, `linux`, or `windows`).
pub fn plan_package_launch(path: &Path, os: &str) -> Result<LaunchRequest, UpdaterError> {
    let format = detect_package_format(path, os)?;
    let path_string = path.to_string_lossy().into_owned();
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .into_owned();
    match format {
        PackageFormat::MacosAppArchive
        | PackageFormat::MacosAppBundle
        | PackageFormat::MacosDiskImage
        | PackageFormat::MacosInstallerPkg => Ok(LaunchRequest {
            program: "/usr/bin/open".to_owned(),
            args: vec![path_string],
            make_executable: false,
        }),
        PackageFormat::WindowsExe => Ok(LaunchRequest {
            program: path_string,
            args: Vec::new(),
            make_executable: false,
        }),
        PackageFormat::WindowsMsi => Ok(LaunchRequest {
            program: "msiexec".to_owned(),
            args: vec!["/i".to_owned(), path_string],
            make_executable: false,
        }),
        PackageFormat::LinuxAppImage => Ok(LaunchRequest {
            program: path_string,
            args: Vec::new(),
            make_executable: true,
        }),
        PackageFormat::LinuxDeb | PackageFormat::LinuxRpm => Ok(LaunchRequest {
            program: "xdg-open".to_owned(),
            args: vec![parent],
            make_executable: false,
        }),
    }
}

pub(in crate::updater) fn unsupported_package(path: &Path, os: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!(
        "unsupported installer package `{}` on {os}",
        path.display()
    ))
}

/// Writes a verified package under the Spark update cache, atomically extracts
/// macOS `.app.tar.gz` / `.app.tar.zst` bundles, persists the bounded baseline
/// package cache, and launches installer packages without a shell.
pub struct SparkPackageInstaller {
    root: Option<PathBuf>,
    default_root: OnceLock<DefaultUpdatesRoot>,
    macos_target_app: Option<PathBuf>,
    dry_run: bool,
    launcher: Option<LaunchHook>,
    launches: Mutex<Vec<LaunchRequest>>,
}

impl SparkPackageInstaller {
    /// Installs into `<cache_dir>/spark/updates/<version>/` (or
    /// `$SPARK_CONFIG_DIR/updates/<version>/`) and launches.
    pub fn system() -> Self {
        Self {
            root: None,
            default_root: OnceLock::new(),
            macos_target_app: None,
            dry_run: false,
            launcher: None,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Writes into `install_dir/<version>/` and does not spawn the installer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn dry_run(install_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(install_dir.into()),
            default_root: OnceLock::new(),
            macos_target_app: None,
            dry_run: true,
            launcher: None,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Overrides the macOS `.app` bundle path replaced by `.app.tar.gz` / `.app.tar.zst` installs.
    #[cfg_attr(not(all(test, target_os = "macos")), allow(dead_code))]
    pub fn with_macos_target_app(mut self, target_app: impl Into<PathBuf>) -> Self {
        self.macos_target_app = Some(target_app.into());
        self
    }

    /// Overrides the package launcher callback (used in tests to verify relaunch rollback).
    #[cfg_attr(not(all(test, unix)), allow(dead_code))]
    pub fn with_launcher(
        mut self,
        hook: impl Fn(&LaunchRequest) -> Result<(), UpdaterError> + Send + Sync + 'static,
    ) -> Self {
        self.launcher = Some(Arc::new(hook));
        self
    }

    /// Launch plans captured while `dry_run` or a custom launcher hook is set.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn launches(&self) -> Vec<LaunchRequest> {
        lock_mutex(&self.launches).clone()
    }

    /// Sweeps orphaned `.pending`/`.tmp`/`.spark-app-*` staging files left by
    /// interrupted updates without creating new directories when uninitialized.
    pub(in crate::updater) fn cleanup_startup_staging(&self) {
        if let Some(root) = &self.root {
            cleanup_orphaned_staging(root);
        } else if let Ok(root) = self.updates_root() {
            cleanup_orphaned_staging(&root);
        }
        if let Some(target_app) = &self.macos_target_app
            && let Some(parent) = target_app.parent()
        {
            sweep_orphaned_entries_in_dir(parent, true);
        }
    }

    pub(in crate::updater) fn updates_root(&self) -> Result<PathBuf, UpdaterError> {
        let root = if let Some(root) = &self.root {
            root.clone()
        } else if let Some(cached) = self.default_root.get() {
            cached.path().to_path_buf()
        } else {
            let resolved = resolve_default_updates_root()?;
            let fallback = resolved.path().to_path_buf();
            let _ = self.default_root.set(resolved);
            self.default_root
                .get()
                .map(|root| root.path().to_path_buf())
                .unwrap_or(fallback)
        };
        ensure_not_symlink(&root)?;
        Ok(root)
    }

    pub(in crate::updater) fn baseline_cache(&self) -> Result<BaselineCache, UpdaterError> {
        Ok(BaselineCache::new(self.updates_root()?))
    }

    pub(in crate::updater) fn version_dir(&self, version: &str) -> Result<PathBuf, UpdaterError> {
        let safe_version = sanitize_artifact_filename(version)?;
        let dir = self.updates_root()?.join(safe_version);
        ensure_not_symlink(&dir)?;
        Ok(dir)
    }

    fn execute_launch(&self, plan: &LaunchRequest) -> Result<(), UpdaterError> {
        if let Some(hook) = &self.launcher {
            lock_mutex(&self.launches).push(plan.clone());
            return hook(plan);
        }
        if self.dry_run {
            lock_mutex(&self.launches).push(plan.clone());
            return Ok(());
        }
        spawn_launch(plan)
    }

    fn install_macos_archive(
        &self,
        update: &AvailableUpdate,
        file_name: &str,
        version: &str,
        artifact_bytes: &[u8],
    ) -> Result<(), UpdaterError> {
        let version_dir = self.version_dir(version)?;
        let archive_path = write_atomic(&version_dir, file_name, artifact_bytes)?;
        let swap_result = install_macos_app_archive(
            MacosSwapRequest {
                archive_path: &archive_path,
                version_dir: &version_dir,
                target_app_override: self.macos_target_app.as_deref(),
                dry_run: self.dry_run,
            },
            |outcome| {
                let app_path = match outcome {
                    MacosInstallOutcome::SwappedInPlace(path)
                    | MacosInstallOutcome::ExtractedToCache(path) => path,
                };
                let plan = plan_package_launch(app_path, "macos")?;
                self.execute_launch(&plan)
            },
        );
        let _ = fs::remove_file(&archive_path);
        let _ = fs::remove_dir(&version_dir);
        swap_result?;
        let _ = self.baseline_cache().and_then(|cache| {
            cache.store(version, &update.platform_key, file_name, artifact_bytes)
        });
        Ok(())
    }
}

impl UpdateInstaller for SparkPackageInstaller {
    fn install_package(
        &self,
        update: &AvailableUpdate,
        artifact_bytes: &[u8],
    ) -> Result<(), UpdaterError> {
        let file_name = artifact_filename(&update.release.url)?;
        let format = detect_package_format(Path::new(&file_name), std::env::consts::OS)?;
        if format == PackageFormat::MacosAppBundle {
            return Err(unsupported_package(
                Path::new(&file_name),
                std::env::consts::OS,
            ));
        }
        let version = update.target_version.to_string();
        if format == PackageFormat::MacosAppArchive {
            return self.install_macos_archive(update, &file_name, &version, artifact_bytes);
        }

        let version_dir = self.version_dir(&version)?;
        let path = write_atomic(&version_dir, &file_name, artifact_bytes)?;
        ensure_regular_non_symlink_file(&path)?;
        let plan = plan_package_launch(&path, std::env::consts::OS)?;
        if let Err(err) = (|| -> Result<(), UpdaterError> {
            if plan.make_executable {
                make_executable(&path)?;
            }
            self.execute_launch(&plan)
        })() {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_dir(&version_dir);
            return Err(err);
        }
        let _ = self.baseline_cache().and_then(|cache| {
            cache.store(&version, &update.platform_key, &file_name, artifact_bytes)
        });
        Ok(())
    }
}

pub(in crate::updater) fn progress_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let percent = downloaded.saturating_mul(100) / total;
    u8::try_from(percent.min(100)).unwrap_or(100)
}
