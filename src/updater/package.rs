use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use draki_plugin_updater::{AvailableUpdate, UpdateInstaller, UpdaterError};

use super::baseline::{BaselineCache, DefaultUpdatesRoot, resolve_default_updates_root};
use super::engine::lock_mutex;
pub use super::fs_util::sanitize_artifact_filename;
pub(in crate::updater) use super::fs_util::{
    artifact_filename, install_io, make_executable, spawn_launch, unsafe_filename, write_atomic,
};
use super::macos_swap::{MacosInstallOutcome, install_macos_app_archive};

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
            let is_app_targz = lower_name
                .strip_suffix(".app.tar.gz")
                .is_some_and(|stem| !stem.is_empty())
                || lower_name
                    .strip_suffix(".app.tgz")
                    .is_some_and(|stem| !stem.is_empty());
            if is_app_targz {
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
/// macOS `.app.tar.gz` bundles, persists the bounded baseline package cache,
/// and launches installer packages without a shell.
pub struct SparkPackageInstaller {
    root: Option<PathBuf>,
    default_root: OnceLock<DefaultUpdatesRoot>,
    macos_target_app: Option<PathBuf>,
    dry_run: bool,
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
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Overrides the macOS `.app` bundle path replaced by `.app.tar.gz` installs.
    #[cfg_attr(not(all(target_os = "macos", test)), allow(dead_code))]
    pub fn with_macos_target_app(mut self, target_app: impl Into<PathBuf>) -> Self {
        self.macos_target_app = Some(target_app.into());
        self
    }

    /// Launch plans captured while `dry_run` is set.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn launches(&self) -> Vec<LaunchRequest> {
        lock_mutex(&self.launches).clone()
    }

    pub(in crate::updater) fn updates_root(&self) -> Result<PathBuf, UpdaterError> {
        if let Some(root) = &self.root {
            return Ok(root.clone());
        }
        if let Some(cached) = self.default_root.get() {
            return Ok(cached.path().to_path_buf());
        }
        let resolved = resolve_default_updates_root()?;
        let fallback = resolved.path().to_path_buf();
        let _ = self.default_root.set(resolved);
        Ok(self
            .default_root
            .get()
            .map(|root| root.path().to_path_buf())
            .unwrap_or(fallback))
    }

    pub(in crate::updater) fn baseline_cache(&self) -> Result<BaselineCache, UpdaterError> {
        Ok(BaselineCache::new(self.updates_root()?))
    }

    pub(in crate::updater) fn version_dir(&self, version: &str) -> Result<PathBuf, UpdaterError> {
        Ok(self.updates_root()?.join(version))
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
        let outcome = match install_macos_app_archive(
            &archive_path,
            &version_dir,
            self.macos_target_app.as_deref(),
            self.dry_run,
        ) {
            Ok(outcome) => outcome,
            Err(err) => {
                let _ = fs::remove_file(&archive_path);
                let _ = fs::remove_dir(&version_dir);
                return Err(err);
            }
        };
        self.baseline_cache()?
            .store(version, &update.platform_key, file_name, artifact_bytes)?;
        let _ = fs::remove_file(&archive_path);
        let _ = fs::remove_dir(&version_dir);

        match outcome {
            MacosInstallOutcome::SwappedInPlace(app_path) => {
                if self.dry_run {
                    let plan = plan_package_launch(&app_path, "macos")?;
                    lock_mutex(&self.launches).push(plan);
                }
                Ok(())
            }
            MacosInstallOutcome::ExtractedToCache(app_path) => {
                let plan = plan_package_launch(&app_path, "macos")?;
                if self.dry_run {
                    lock_mutex(&self.launches).push(plan);
                    Ok(())
                } else {
                    spawn_launch(&plan)
                }
            }
        }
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
        let plan = plan_package_launch(&path, std::env::consts::OS)?;
        if plan.make_executable {
            make_executable(&path)?;
        }
        if self.dry_run {
            lock_mutex(&self.launches).push(plan);
        } else {
            spawn_launch(&plan)?;
        }
        self.baseline_cache()?
            .store(&version, &update.platform_key, &file_name, artifact_bytes)?;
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
