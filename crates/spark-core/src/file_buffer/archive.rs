use std::collections::HashSet;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use super::*;

pub(super) fn archive_paths(
    paths: &[PathBuf],
    destination_dir: &Path,
    archive_name: Option<&str>,
) -> Result<PathBuf> {
    ensure_nonempty(paths)?;
    let missing = paths
        .iter()
        .filter(|path| !path_occupied(path))
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        bail!("cannot archive missing paths: {}", missing.join(", "));
    }
    let staging = TempDirGuard::create("spark-archive")?;
    stage_sources(paths, staging.path())?;
    let destination = reserve_archive_path(destination_dir, archive_name)?;
    if let Err(err) = write_archive(staging.path(), &destination) {
        let _ = fs::remove_file(&destination);
        return Err(err);
    }
    Ok(destination)
}

pub(super) fn stage_sources(paths: &[PathBuf], staging: &Path) -> Result<()> {
    let mut used = HashSet::new();
    for path in paths {
        let name = unique_entry_name(&display_name(path), &mut used);
        stage_one(path, &staging.join(name))?;
    }
    Ok(())
}

pub(super) fn stage_one(src: &Path, dest: &Path) -> Result<()> {
    if Path::new(DITTO_BIN).is_file() {
        let output = Command::new(DITTO_BIN)
            .arg("--")
            .arg(src)
            .arg(dest)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run {DITTO_BIN}"))?;
        return ensure_success("ditto", &output);
    }
    copy_exclusive(src, dest).with_context(|| format!("failed to stage {}", src.display()))
}

pub(super) fn write_archive(staging: &Path, destination: &Path) -> Result<()> {
    if Path::new(DITTO_BIN).is_file() {
        let output = Command::new(DITTO_BIN)
            .arg("-c")
            .arg("-k")
            .arg("--sequesterRsrc")
            .arg("--")
            .arg(staging)
            .arg(destination)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run {DITTO_BIN}"))?;
        return ensure_success("ditto", &output);
    }
    if cfg!(target_os = "windows") {
        return run_windows_tar_zip(staging, destination);
    }
    run_zip(staging, destination)
}

pub(super) fn resolve_zip_bin(path_env: Option<&OsStr>) -> Option<PathBuf> {
    let default = Path::new(ZIP_BIN);
    if default.is_file() {
        return Some(default.to_path_buf());
    }
    resolve_zip_in_path(path_env)
}

pub(super) fn resolve_zip_in_path(path_env: Option<&OsStr>) -> Option<PathBuf> {
    let path_env = path_env?;
    let bin_name = if cfg!(windows) { "zip.exe" } else { "zip" };
    env::split_paths(path_env)
        .map(|dir| dir.join(bin_name))
        .find(|candidate| candidate.is_file())
}

pub(super) fn zip_command_args(destination: &Path, names: &[OsString]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-r"),
        OsString::from("-X"),
        OsString::from("-y"),
        OsString::from("-q"),
        destination.as_os_str().to_os_string(),
        OsString::from("--"),
    ];
    args.extend(names.iter().cloned());
    args
}

pub(super) fn windows_tar_program(system_root: Option<&OsStr>) -> PathBuf {
    if let Some(root) = system_root {
        let sys_tar = PathBuf::from(root).join("System32").join("tar.exe");
        if sys_tar.is_file() {
            return sys_tar;
        }
    }
    PathBuf::from("tar.exe")
}

pub(super) fn windows_tar_zip_args(destination: &Path, names: &[OsString]) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("-a"),
        OsString::from("-cf"),
        destination.as_os_str().to_os_string(),
        OsString::from("--"),
    ];
    args.extend(names.iter().cloned());
    args
}

pub(super) fn run_windows_tar_zip(staging: &Path, destination: &Path) -> Result<()> {
    let dest_abs = lexical_absolute(destination).unwrap_or_else(|| destination.to_path_buf());
    let names = staging_names(staging)?;
    let tar_bin = windows_tar_program(env::var_os("SystemRoot").as_deref());
    let mut cmd = Command::new(&tar_bin);
    cmd.current_dir(staging)
        .args(windows_tar_zip_args(&dest_abs, &names))
        .stdin(Stdio::null());
    apply_no_window(&mut cmd);
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {}", tar_bin.display()))?;
    ensure_success("tar.exe", &output)
}

pub(super) fn run_zip(staging: &Path, destination: &Path) -> Result<()> {
    let Some(zip_bin) = resolve_zip_bin(env::var_os("PATH").as_deref()) else {
        bail!("neither {DITTO_BIN} nor zip is available");
    };
    let dest_abs = lexical_absolute(destination).unwrap_or_else(|| destination.to_path_buf());
    if path_occupied(&dest_abs) {
        fs::remove_file(&dest_abs).with_context(|| {
            format!("failed to replace reserved archive {}", dest_abs.display())
        })?;
    }
    let names = staging_names(staging)?;
    let mut cmd = Command::new(&zip_bin);
    cmd.current_dir(staging)
        .args(zip_command_args(&dest_abs, &names))
        .stdin(Stdio::null());
    apply_no_window(&mut cmd);
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {}", zip_bin.display()))?;
    ensure_success("zip", &output)
}

pub(super) fn staging_names(staging: &Path) -> Result<Vec<OsString>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(staging).context("failed to read archive staging directory")? {
        let entry = entry.context("failed to read archive staging entry")?;
        names.push(entry.file_name());
    }
    if names.is_empty() {
        bail!("nothing to archive");
    }
    Ok(names)
}

pub(super) fn reserve_archive_path(dir: &Path, requested: Option<&str>) -> Result<PathBuf> {
    prepare_directory(dir)?;
    let sanitized = sanitize_archive_name(requested);
    let stem = zip_stem(&sanitized);
    for number in 1..100_000 {
        let name = if number == 1 {
            sanitized.clone()
        } else {
            format!("{stem} ({number}).zip")
        };
        let candidate = dir.join(&name);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                drop(file);
                return Ok(candidate);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists || candidate.is_dir() => {}
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("failed to reserve {}", candidate.display()));
            }
        }
    }
    bail!(
        "could not allocate a unique archive name in {}",
        dir.display()
    )
}

pub(super) fn sanitize_archive_name(requested: Option<&str>) -> String {
    let Some(raw) = requested.map(str::trim).filter(|value| !value.is_empty()) else {
        return DEFAULT_ARCHIVE_NAME.to_string();
    };
    let Some(file_name) = Path::new(raw)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
    else {
        return DEFAULT_ARCHIVE_NAME.to_string();
    };
    if file_name.to_ascii_lowercase().ends_with(".zip") {
        file_name.to_string()
    } else {
        format!("{file_name}.zip")
    }
}

pub(super) fn zip_stem(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Spark Archive")
        .to_string()
}

pub(super) fn unique_entry_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    for number in 2..100_000 {
        let candidate = disambiguate_name(base, number);
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let fallback = format!("{base}-{}", used.len() + 1);
    used.insert(fallback.clone());
    fallback
}

pub(super) fn disambiguate_name(base: &str, number: usize) -> String {
    let path = Path::new(base);
    match (
        path.file_stem().and_then(|stem| stem.to_str()),
        path.extension().and_then(|ext| ext.to_str()),
    ) {
        (Some(stem), Some(ext)) if !stem.is_empty() && !base.starts_with('.') => {
            format!("{stem} ({number}).{ext}")
        }
        _ => format!("{base} ({number})"),
    }
}

pub(super) struct TempDirGuard(PathBuf);

impl TempDirGuard {
    pub(super) fn create(prefix: &str) -> Result<Self> {
        Ok(Self(unique_temp_dir(prefix)?))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) fn unique_temp_dir(prefix: &str) -> Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    for _ in 0..32 {
        let nonce = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = env::temp_dir().join(format!("{prefix}-{}-{nanos}-{nonce}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(err).context("failed to create an archive staging directory");
            }
        }
    }
    bail!("could not create an archive staging directory")
}
