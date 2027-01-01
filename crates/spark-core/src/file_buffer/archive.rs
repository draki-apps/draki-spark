#![allow(unused_imports)]
#[allow(unused_imports)]
use std::collections::HashSet;

use std::env;

use std::ffi::OsString;

use std::fs::{self, File, OpenOptions};

use std::io::{self, ErrorKind};

use std::path::{Component, Path, PathBuf};

use std::process::{Command, Output, Stdio};

use std::sync::Mutex;

use std::sync::atomic::{AtomicU64, Ordering};

use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use std::ffi::{CString, c_char};

use anyhow::{Context, Result, bail};

use serde::{Deserialize, Serialize};

use crate::files::shorten_home_path;

use crate::model::{ItemAction, ItemKind, SearchItem};

#[allow(unused_imports)]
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
            .arg(staging)
            .arg(destination)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run {DITTO_BIN}"))?;
        return ensure_success("ditto", &output);
    }
    if Path::new(ZIP_BIN).is_file() {
        return run_zip(staging, destination);
    }
    bail!("neither {DITTO_BIN} nor {ZIP_BIN} is available");
}

pub(super) fn run_zip(staging: &Path, destination: &Path) -> Result<()> {
    if path_occupied(destination) {
        fs::remove_file(destination).with_context(|| {
            format!(
                "failed to replace reserved archive {}",
                destination.display()
            )
        })?;
    }
    let names = staging_names(staging)?;
    let output = Command::new(ZIP_BIN)
        .current_dir(staging)
        .arg("-r")
        .arg("-X")
        .arg("-y")
        .arg("-q")
        .arg(destination)
        .args(&names)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("failed to run {ZIP_BIN}"))?;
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
