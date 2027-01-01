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

pub(super) fn transfer_paths(
    paths: &[PathBuf],
    destination_dir: &Path,
    op: TransferOp,
) -> Result<TransferReport> {
    prepare_directory(destination_dir)?;
    let mut report = TransferReport::default();
    for src in paths {
        if !path_occupied(src) {
            report.failures.push(format!("missing {}", src.display()));
            continue;
        }
        let Some(name) = src.file_name().filter(|name| !name.is_empty()) else {
            report
                .failures
                .push(format!("cannot {} {}", op.verb(), src.display()));
            continue;
        };
        if refuses_self_transfer(src, destination_dir) {
            report.failures.push(format!(
                "cannot {} a directory into itself: {}",
                op.verb(),
                src.display()
            ));
            continue;
        }
        let dest = destination_dir.join(name);
        if paths_equivalent(src, &dest) {
            report.skipped += 1;
            continue;
        }
        match transfer_one(op, src, &dest) {
            Ok(TransferEffect::Done) => report.done += 1,
            Ok(TransferEffect::Skipped) => report.skipped += 1,
            Err(err) => report.failures.push(err.to_string()),
        }
    }
    if !report.failures.is_empty() {
        bail!("{}; {}", report.toast(op), report.failures.join("; "));
    }
    Ok(report)
}

pub(super) fn transfer_one(op: TransferOp, src: &Path, dest: &Path) -> Result<TransferEffect> {
    match op {
        TransferOp::Copy => copy_one(src, dest),
        TransferOp::Move => move_one(src, dest),
    }
}

pub(super) fn copy_one(src: &Path, dest: &Path) -> Result<TransferEffect> {
    if path_occupied(dest) {
        return Ok(TransferEffect::Skipped);
    }
    match copy_exclusive(src, dest) {
        Ok(()) => Ok(TransferEffect::Done),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(TransferEffect::Skipped),
        Err(err) => {
            let _ = remove_path(dest);
            Err(err)
                .with_context(|| format!("failed to copy {} to {}", src.display(), dest.display()))
        }
    }
}

pub(super) fn move_one(src: &Path, dest: &Path) -> Result<TransferEffect> {
    move_one_inner(src, dest, false)
}

pub(super) fn move_one_inner(src: &Path, dest: &Path, force_copy: bool) -> Result<TransferEffect> {
    if path_occupied(dest) {
        return Ok(TransferEffect::Skipped);
    }
    if !force_copy {
        match rename_exclusive(src, dest) {
            Ok(()) => return Ok(TransferEffect::Done),
            Err(err) if is_cross_device(&err) => {}
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                return Ok(TransferEffect::Skipped);
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    format!("failed to move {} to {}", src.display(), dest.display())
                });
            }
        }
    }
    move_by_copy(src, dest)
        .with_context(|| format!("failed to move {} to {}", src.display(), dest.display()))?;
    Ok(TransferEffect::Done)
}

pub(super) fn move_by_copy(src: &Path, dest: &Path) -> io::Result<()> {
    if let Err(err) = copy_exclusive(src, dest) {
        if err.kind() != ErrorKind::AlreadyExists {
            let _ = remove_path(dest);
        }
        return Err(err);
    }
    if let Err(err) = remove_path(src) {
        let _ = remove_path(dest);
        return Err(err);
    }
    Ok(())
}

pub(super) fn copy_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(src)?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        let target = fs::read_link(src)?;
        return symlink_exclusive(&target, dest);
    }
    if file_type.is_dir() {
        fs::create_dir(dest)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_exclusive(&entry.path(), &dest.join(entry.file_name()))?;
        }
        return Ok(());
    }
    if !file_type.is_file() {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            format!("unsupported file type at {}", src.display()),
        ));
    }
    let mut input = File::open(src)?;
    let mut output = OpenOptions::new().write(true).create_new(true).open(dest)?;
    io::copy(&mut input, &mut output)?;
    let _ = output.set_permissions(metadata.permissions());
    Ok(())
}

pub(super) fn symlink_exclusive(target: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, dest)
    }
    #[cfg(not(unix))]
    {
        let _ = (target, dest);
        Err(io::Error::new(
            ErrorKind::Unsupported,
            "symlink copy requires unix",
        ))
    }
}

/// Renames `src` onto `dest` only when `dest` does not already exist.
///
/// macOS uses `renamex_np(RENAME_EXCL)`. Other platforms reject an existing destination
/// before calling `rename`; that check is not atomic.
pub(super) fn rename_exclusive(src: &Path, dest: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        rename_exclusive_macos(src, dest)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if path_occupied(dest) {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
        fs::rename(src, dest)
    }
}

#[cfg(target_os = "macos")]
pub(super) fn rename_exclusive_macos(src: &Path, dest: &Path) -> io::Result<()> {
    let from = c_path(src)?;
    let to = c_path(dest)?;
    // SAFETY: both pointers come from `CString`s that outlive this call.
    let rc = unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
pub(super) fn c_path(path: &Path) -> io::Result<CString> {
    use std::os::unix::ffi::OsStrExt;
    CString::new(path.as_os_str().as_bytes()).map_err(|_| {
        io::Error::new(
            ErrorKind::InvalidInput,
            "path contains an interior NUL byte",
        )
    })
}

pub(super) fn remove_path(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    if metadata.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

pub(super) fn refuses_self_transfer(src: &Path, destination_dir: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(src) else {
        return false;
    };
    if !metadata.is_dir() {
        return false;
    }
    let src_key = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let dest_key =
        fs::canonicalize(destination_dir).unwrap_or_else(|_| destination_dir.to_path_buf());
    dest_key == src_key || dest_key.starts_with(&src_key)
}

pub(super) fn prepare_directory(dir: &Path) -> Result<()> {
    if dir.as_os_str().is_empty() {
        bail!("destination directory is empty");
    }
    match fs::metadata(dir) {
        Ok(metadata) if metadata.is_dir() => Ok(()),
        Ok(_) => bail!("destination is not a directory: {}", dir.display()),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))
        }
        Err(err) => Err(err).with_context(|| format!("failed to inspect {}", dir.display())),
    }
}

pub(super) fn path_occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub(super) fn is_cross_device(err: &io::Error) -> bool {
    err.kind() == ErrorKind::CrossesDevices || err.raw_os_error() == Some(18)
}

pub(super) fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let expanded = expand_home(path);
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(&expanded))
            .unwrap_or(expanded)
    };
    let normalized = normalize_lexical(&absolute);
    if normalized.as_os_str().is_empty() {
        None
    } else {
        Some(normalized)
    }
}

pub(super) fn expand_home(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    path.to_path_buf()
}

pub(super) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::ParentDir) | None => normalized.push(".."),
                Some(Component::RootDir | Component::CurDir | Component::Prefix(_)) => {}
            },
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

pub(super) fn paths_equivalent(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}
