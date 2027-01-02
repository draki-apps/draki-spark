//! Filesystem target validation, special-device/FIFO guards, and bounded symlink resolution.

use std::borrow::Cow;
use std::fs::{File, FileType, Metadata};
use std::io;
use std::path::{Component, Path, PathBuf};

pub(crate) const MAX_SYMLINK_HOPS: usize = 16;
pub(crate) const MAX_PATH_DEPTH: usize = 128;
pub(crate) const MAX_PATH_BYTES: usize = 4_096;

#[derive(Debug, Clone)]
pub(crate) struct VerifiedTarget {
    pub(crate) metadata: Metadata,
    pub(crate) resolved_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DirChildState {
    Directory,
    RegularFile(u64),
    ExternalSymlink,
    BlockedSpecial,
    BrokenOrUnreadable,
}

/// Validates `path` before any preview provider or file reader touches it.
///
/// Rejects special files (FIFOs, character/block devices such as `/dev/zero`, sockets),
/// pseudo-filesystems (`/proc`, `/sys`), Windows device namespaces (`\\.\`, `CON`, `NUL`, etc.),
/// excessive path depth, and symlink loops or symlinks targeting special devices.
pub(crate) fn verify_preview_target(path: &Path) -> Result<VerifiedTarget, String> {
    validate_lexical_path(path)?;
    let mut current = path.to_path_buf();
    for hop in 0..=MAX_SYMLINK_HOPS {
        validate_lexical_path(&current)?;
        if is_pseudo_stream_path(&current) || is_windows_device_path(&current) {
            return Err("Preview rejected: special device or virtual stream path".to_string());
        }
        let sym_meta = std::fs::symlink_metadata(&current)
            .map_err(|err| format!("Unable to read path: {err}"))?;
        let ft = sym_meta.file_type();
        if is_special_file_type(&ft) {
            return Err("Preview rejected: special device, FIFO, or socket".to_string());
        }
        if ft.is_symlink() {
            if hop >= MAX_SYMLINK_HOPS {
                return Err("Preview rejected: symlink loop or excessive symlink depth".to_string());
            }
            let link_target = std::fs::read_link(&current)
                .map_err(|err| format!("Unable to read path: {err}"))?;
            current = resolve_link_step(&current, &link_target);
            continue;
        }
        if !sym_meta.is_file() && !sym_meta.is_dir() {
            return Err("Preview rejected: unsupported non-regular file".to_string());
        }
        return Ok(VerifiedTarget {
            metadata: sym_meta,
            resolved_path: current,
        });
    }
    Err("Preview rejected: symlink loop or excessive symlink depth".to_string())
}

/// Opens a regular file only after verifying it is not a FIFO, device, socket, or pseudo-stream,
/// then re-checks `fstat` on the opened descriptor to close TOCTOU races.
pub(crate) fn open_regular_file(path: &Path) -> io::Result<(File, Metadata)> {
    let verified = verify_preview_target(path)
        .map_err(|msg| io::Error::new(io::ErrorKind::InvalidInput, msg))?;
    if !verified.metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "target is not a regular file",
        ));
    }
    let file = File::open(&verified.resolved_path)?;
    let opened_meta = file.metadata()?;
    if is_special_file_type(&opened_meta.file_type()) || !opened_meta.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "opened descriptor is not a regular file",
        ));
    }
    Ok((file, opened_meta))
}

/// Inspects a directory child safely without blocking on FIFOs/devices or following
/// symlinks outside `canonical_dir_root`.
pub(crate) fn inspect_dir_child(
    canonical_dir_root: Option<&Path>,
    child_path: &Path,
    entry_ft: Option<FileType>,
) -> DirChildState {
    if is_windows_device_path(child_path) || is_pseudo_stream_path(child_path) {
        return DirChildState::BlockedSpecial;
    }
    let ft = match entry_ft {
        Some(ft) => ft,
        None => match std::fs::symlink_metadata(child_path) {
            Ok(meta) => meta.file_type(),
            Err(_) => return DirChildState::BrokenOrUnreadable,
        },
    };
    if is_special_file_type(&ft) {
        return DirChildState::BlockedSpecial;
    }
    if !ft.is_symlink() {
        if ft.is_dir() {
            return DirChildState::Directory;
        }
        if ft.is_file() {
            let len = std::fs::symlink_metadata(child_path)
                .map(|m| m.len())
                .unwrap_or(0);
            return DirChildState::RegularFile(len);
        }
        return DirChildState::BlockedSpecial;
    }

    let Ok(verified) = verify_preview_target(child_path) else {
        return if symlink_targets_special_or_loop(child_path) {
            DirChildState::BlockedSpecial
        } else {
            DirChildState::BrokenOrUnreadable
        };
    };

    if let Some(root) = canonical_dir_root {
        let canonical_target = std::fs::canonicalize(&verified.resolved_path)
            .unwrap_or_else(|_| verified.resolved_path.clone());
        if !canonical_target.starts_with(root) {
            return DirChildState::ExternalSymlink;
        }
    }

    if verified.metadata.is_dir() {
        DirChildState::Directory
    } else if verified.metadata.is_file() {
        DirChildState::RegularFile(verified.metadata.len())
    } else {
        DirChildState::BlockedSpecial
    }
}

fn symlink_targets_special_or_loop(path: &Path) -> bool {
    let mut current = path.to_path_buf();
    for hop in 0..=MAX_SYMLINK_HOPS {
        if is_pseudo_stream_path(&current) || is_windows_device_path(&current) {
            return true;
        }
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            return false;
        };
        let ft = meta.file_type();
        if is_special_file_type(&ft) {
            return true;
        }
        if !ft.is_symlink() {
            return false;
        }
        if hop >= MAX_SYMLINK_HOPS {
            return true;
        }
        let Ok(next) = std::fs::read_link(&current) else {
            return false;
        };
        current = resolve_link_step(&current, &next);
    }
    true
}

fn resolve_link_step(link_path: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        target.to_path_buf()
    } else {
        link_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(target)
    }
}

pub(crate) fn validate_lexical_path(path: &Path) -> Result<(), String> {
    let raw = path.as_os_str();
    if raw.is_empty() {
        return Err("Unable to read path: empty path".to_string());
    }
    let encoded = raw.as_encoded_bytes();
    if encoded.len() > MAX_PATH_BYTES {
        return Err("Preview rejected: path length exceeds safety limit".to_string());
    }
    if encoded.contains(&0) {
        return Err("Preview rejected: path contains NUL byte".to_string());
    }
    let mut depth = 0usize;
    for component in path.components() {
        if matches!(component, Component::Normal(_)) {
            depth += 1;
            if depth > MAX_PATH_DEPTH {
                return Err("Preview rejected: directory nesting exceeds safety limit".to_string());
            }
        }
    }
    Ok(())
}

pub(crate) fn is_special_file_type(ft: &FileType) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        ft.is_fifo() || ft.is_char_device() || ft.is_block_device() || ft.is_socket()
    }
    #[cfg(not(unix))]
    {
        let _ = ft;
        false
    }
}

/// Detects Linux `/proc`, `/sys`, and `/dev` stream pseudo-paths.
pub(crate) fn is_pseudo_stream_path(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text == "/proc"
        || text.starts_with("/proc/")
        || text == "/sys"
        || text.starts_with("/sys/")
        || text == "/dev/fd"
        || text.starts_with("/dev/fd/")
}

/// Detects Windows Win32 device namespaces (`\\.\`, `\\?\pipe\`) and reserved DOS device stems
/// (`CON`, `PRN`, `AUX`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`) across all host platforms.
pub(crate) fn is_windows_device_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\.\") || raw.starts_with("//./") {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(r"\\?\pipe\") || lower.starts_with("//?/pipe/") {
        return true;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name
        .split(['.', ':'])
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Guards external CLI tools (`ffmpeg`, `ffprobe`, `mutool`, `pdfinfo`, `pdftotext`) against
/// treating a relative filename starting with `-` as a command-line option.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn safe_cli_path_arg(path: &Path) -> Cow<'_, str> {
    let lossy = path.to_string_lossy();
    if lossy.starts_with('-') {
        Cow::Owned(format!("./{lossy}"))
    } else {
        lossy
    }
}
