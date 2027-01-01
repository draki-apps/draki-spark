#![allow(unused_imports)]
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use draki_plugin_updater::{
    AvailableUpdate, ByteRange, InstallSummary, UpdateCheckResult, UpdateInstaller, UpdateListener,
    UpdateProgress, UpdateTransport, UpdaterConfig, UpdaterEngine, UpdaterError, UpdaterPlugin,
};
use draki_runtime::AppHandle;
use serde::{Deserialize, Serialize};
use url::Url;

use super::engine::*;
use super::http::*;
use super::state::*;
use super::transport::*;

/// How a verified package should be opened. `program` and `args` are passed
/// straight to [`std::process::Command`] — there is no shell in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub program: String,
    pub args: Vec<String>,
    pub make_executable: bool,
}
/// Chooses an installer command for `path` on `os` (`macos`, `linux`, or `windows`).
pub fn plan_package_launch(path: &Path, os: &str) -> Result<LaunchRequest, UpdaterError> {
    let ext = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let path_string = path.to_string_lossy().into_owned();
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_string_lossy()
        .into_owned();
    match os {
        "macos" => match ext.as_str() {
            "dmg" | "pkg" => Ok(LaunchRequest {
                program: "/usr/bin/open".to_owned(),
                args: vec![path_string],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        "windows" => match ext.as_str() {
            "exe" => Ok(LaunchRequest {
                program: path_string,
                args: Vec::new(),
                make_executable: false,
            }),
            "msi" => Ok(LaunchRequest {
                program: "msiexec".to_owned(),
                args: vec!["/i".to_owned(), path_string],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        "linux" => match ext.as_str() {
            "appimage" => Ok(LaunchRequest {
                program: path_string,
                args: Vec::new(),
                make_executable: true,
            }),
            "deb" | "rpm" => Ok(LaunchRequest {
                program: "xdg-open".to_owned(),
                args: vec![parent],
                make_executable: false,
            }),
            _ => Err(unsupported_package(path, os)),
        },
        _ => Err(unsupported_package(path, os)),
    }
}
pub(in crate::updater) fn unsupported_package(path: &Path, os: &str) -> UpdaterError {
    UpdaterError::InstallFailed(format!(
        "unsupported installer package `{}` on {os}",
        path.display()
    ))
}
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
        || trimmed.chars().any(|ch| ch.is_control());
    if unsafe_name {
        return Err(unsafe_filename(name));
    }
    Ok(trimmed.to_owned())
}
pub(in crate::updater) fn artifact_filename(raw_url: &str) -> Result<String, UpdaterError> {
    let path = release_path(raw_url);
    let decoded = percent_decode(&path);
    let traverses = decoded.chars().any(|ch| ch.is_control())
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
pub(in crate::updater) fn write_atomic(
    dir: &Path,
    file_name: &str,
    bytes: &[u8],
) -> Result<PathBuf, UpdaterError> {
    fs::create_dir_all(dir).map_err(install_io)?;
    let dest = dir.join(file_name);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(".{file_name}.{}.{nanos:x}.tmp", std::process::id()));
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
    if dest.exists()
        && let Err(err) = fs::remove_file(&dest)
    {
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).map_err(install_io)?.permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).map_err(install_io)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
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
/// Writes a verified package under the Spark update cache and launches it.
///
/// `dry_run` still writes and, on Linux AppImages, marks the file executable,
/// but records [`LaunchRequest`] instead of spawning a process.
pub struct SparkPackageInstaller {
    root: Option<PathBuf>,
    dry_run: bool,
    launches: Mutex<Vec<LaunchRequest>>,
}
impl SparkPackageInstaller {
    /// Installs into `dirs::cache_dir()/spark/updates/<version>/` and launches.
    pub fn system() -> Self {
        Self {
            root: None,
            dry_run: false,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Writes into `install_dir/<version>/` and does not spawn the installer.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn dry_run(install_dir: impl Into<PathBuf>) -> Self {
        Self {
            root: Some(install_dir.into()),
            dry_run: true,
            launches: Mutex::new(Vec::new()),
        }
    }

    /// Launch plans captured while `dry_run` is set.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn launches(&self) -> Vec<LaunchRequest> {
        lock_mutex(&self.launches).clone()
    }

    pub(in crate::updater) fn version_dir(&self, version: &str) -> Result<PathBuf, UpdaterError> {
        let root = match &self.root {
            Some(root) => root.clone(),
            None => dirs::cache_dir()
                .ok_or_else(|| {
                    UpdaterError::InstallFailed("cache directory is unavailable".to_owned())
                })?
                .join("spark")
                .join("updates"),
        };
        Ok(root.join(version))
    }
}
impl UpdateInstaller for SparkPackageInstaller {
    fn install_package(
        &self,
        update: &AvailableUpdate,
        artifact_bytes: &[u8],
    ) -> Result<(), UpdaterError> {
        let file_name = artifact_filename(&update.release.url)?;
        let version_dir = self.version_dir(&update.target_version.to_string())?;
        let path = write_atomic(&version_dir, &file_name, artifact_bytes)?;
        let plan = plan_package_launch(&path, std::env::consts::OS)?;
        if plan.make_executable {
            make_executable(&path)?;
        }
        if self.dry_run {
            lock_mutex(&self.launches).push(plan);
            return Ok(());
        }
        spawn_launch(&plan)
    }
}
pub(in crate::updater) fn progress_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    let percent = downloaded.saturating_mul(100) / total;
    u8::try_from(percent.min(100)).unwrap_or(100)
}
