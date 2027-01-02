use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use draki_plugin_updater::UpdaterError;
use updater_plus::zstd_stream::{MultiFrameZstdDecoder, is_zstd_magic};

use super::fs_util::install_io;

const STREAM_CHUNK_BYTES: usize = 64 * 1024;
pub(in crate::updater) const MAX_ARCHIVE_LISTING_BYTES: u64 = 16 * 1024 * 1024;
pub(in crate::updater) const MAX_SYMLINK_TARGET_BYTES: u64 = 4 * 1024;

/// Resource limits enforced while inspecting or extracting update archives,
/// aligned with `updater-plus` `0.8.1`'s `archive_guard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::updater) struct ArchiveLimits {
    pub(in crate::updater) max_entries: usize,
    pub(in crate::updater) max_total_bytes: u64,
    pub(in crate::updater) max_single_file_bytes: u64,
}

impl ArchiveLimits {
    pub(in crate::updater) const DEFAULT: Self = Self {
        max_entries: 100_000,
        max_total_bytes: 8 * 1024 * 1024 * 1024,
        max_single_file_bytes: 4 * 1024 * 1024 * 1024,
    };
}

/// Validates and normalizes an archive member path into a strict relative path.
///
/// Rejects empty paths, NUL or control characters, leading `/` or `\`,
/// backslashes, colons / Windows drive prefixes (`C:`), `.` segments, and `..`
/// traversal segments across all host platforms.
pub(in crate::updater) fn validate_relative_archive_str(
    raw: &str,
) -> Result<PathBuf, UpdaterError> {
    if raw.is_empty() || raw.contains('\0') || raw.chars().any(char::is_control) {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing unsafe archive entry `{raw}`"
        )));
    }
    if raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\\')
        || raw.contains(':')
        || has_windows_drive_prefix(raw)
    {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing non-relative or drive-prefixed archive entry `{raw}`"
        )));
    }

    let trimmed = raw.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing empty archive root entry `{raw}`"
        )));
    }

    let mut clean = PathBuf::new();
    for segment in trimmed.split('/') {
        if segment.is_empty()
            || segment == "."
            || segment == ".."
            || has_windows_drive_prefix(segment)
        {
            return Err(UpdaterError::InstallFailed(format!(
                "refusing unsafe archive path segment in `{raw}`"
            )));
        }
        clean.push(segment);
    }

    if clean.as_os_str().is_empty() {
        return Err(UpdaterError::InstallFailed(format!(
            "archive entry `{raw}` resolves to empty path"
        )));
    }
    for comp in clean.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(UpdaterError::InstallFailed(format!(
                "archive entry `{raw}` contains disallowed path component"
            )));
        }
    }
    Ok(clean)
}

/// Validates that a symlink or hardlink target remains strictly inside the
/// top-level `.app` bundle directory (when `stay_within_top_dir` is `true`) and
/// never resolves to or outside the bundle root.
pub(in crate::updater) fn validate_link_target(
    entry_rel: &Path,
    link_target: &Path,
    is_hard_link: bool,
    stay_within_top_dir: bool,
) -> Result<(), UpdaterError> {
    let target_str = link_target.to_str().ok_or_else(|| {
        UpdaterError::InstallFailed("archive symlink target is not valid UTF-8".to_owned())
    })?;
    if target_str.is_empty()
        || target_str.contains('\0')
        || target_str.chars().any(char::is_control)
        || u64::try_from(target_str.len()).unwrap_or(u64::MAX) > MAX_SYMLINK_TARGET_BYTES
    {
        return Err(UpdaterError::InstallFailed(
            "archive symlink target is empty, oversized, or contains control characters".to_owned(),
        ));
    }
    if target_str.starts_with('/')
        || target_str.starts_with('\\')
        || target_str.contains('\\')
        || has_windows_drive_prefix(target_str)
    {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing non-relative symlink target `{target_str}`"
        )));
    }

    let entry_parts: Vec<&str> = entry_rel.iter().filter_map(|part| part.to_str()).collect();
    if entry_parts.is_empty() {
        return Err(UpdaterError::InstallFailed(
            "archive symlink entry has empty path".to_owned(),
        ));
    }
    if stay_within_top_dir && entry_parts.len() < 2 {
        return Err(UpdaterError::InstallFailed(format!(
            "top-level bundle root `{}` must not be a symlink",
            entry_rel.display()
        )));
    }

    let min_depth = usize::from(stay_within_top_dir);
    let mut resolved: Vec<&str> = if is_hard_link {
        Vec::new()
    } else {
        entry_parts[..entry_parts.len() - 1].to_vec()
    };

    for segment in target_str.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if resolved.len() <= min_depth {
                    return Err(UpdaterError::InstallFailed(format!(
                        "refusing symlink `{}` -> `{target_str}` escaping macOS bundle root",
                        entry_rel.display()
                    )));
                }
                resolved.pop();
            }
            part => {
                if has_windows_drive_prefix(part) || part.contains(':') {
                    return Err(UpdaterError::InstallFailed(format!(
                        "refusing symlink target `{target_str}` with drive prefix"
                    )));
                }
                resolved.push(part);
            }
        }
    }

    if stay_within_top_dir && resolved.first().copied() != Some(entry_parts[0]) {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlink `{}` -> `{target_str}` leaving top-level bundle `{}`",
            entry_rel.display(),
            entry_parts[0]
        )));
    }
    if stay_within_top_dir && resolved.len() <= 1 {
        return Err(UpdaterError::InstallFailed(format!(
            "refusing symlink `{}` -> `{target_str}` pointing to macOS bundle root itself",
            entry_rel.display()
        )));
    }
    Ok(())
}

/// Copies up to `max_bytes` from `reader` into `writer`, failing immediately if
/// `reader` produces more than `max_bytes`.
pub(in crate::updater) fn copy_bounded<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    max_bytes: u64,
) -> Result<u64, UpdaterError> {
    let mut buf = [0u8; STREAM_CHUNK_BYTES];
    let mut total = 0u64;
    loop {
        let read_len = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(count) => count,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(install_io(err)),
        };
        total = total.saturating_add(u64::try_from(read_len).unwrap_or(u64::MAX));
        if total > max_bytes {
            return Err(UpdaterError::InstallFailed(format!(
                "decompressed archive payload exceeds maximum allowed {max_bytes} bytes"
            )));
        }
        writer.write_all(&buf[..read_len]).map_err(install_io)?;
    }
    Ok(total)
}

/// Rejects extraction or access if any existing path prefix under `root` is a symlink.
#[cfg_attr(not(test), allow(dead_code))]
pub(in crate::updater) fn ensure_no_symlink_ancestors(
    root: &Path,
    rel_path: &Path,
) -> Result<(), UpdaterError> {
    let mut cursor = root.to_path_buf();
    for comp in rel_path.components() {
        cursor.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&cursor)
            && meta.file_type().is_symlink()
        {
            return Err(UpdaterError::InstallFailed(format!(
                "archive path `{}` traverses existing symlink `{}`",
                rel_path.display(),
                cursor.display()
            )));
        }
    }
    Ok(())
}

/// Returns `true` when `archive_path` carries a `.tar.zst`/`.tzst` suffix or
/// begins with an RFC 8878 Zstandard frame magic header.
pub(in crate::updater) fn is_zstd_archive_file(archive_path: &Path) -> Result<bool, UpdaterError> {
    let lower_name = archive_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if lower_name.ends_with(".tar.zst") || lower_name.ends_with(".tzst") {
        return Ok(true);
    }
    let mut file = File::open(archive_path).map_err(install_io)?;
    let mut header = [0u8; 4];
    let read_len = file.read(&mut header).map_err(install_io)?;
    Ok(is_zstd_magic(&header[..read_len]))
}

/// Streams a single- or multi-frame Zstandard `.app.tar.zst` archive into a
/// plain `.tar` file while enforcing `max_bytes`.
pub(in crate::updater) fn decompress_zstd_to_tar_bounded(
    zstd_path: &Path,
    tar_dest: &Path,
    max_bytes: u64,
) -> Result<u64, UpdaterError> {
    let input = File::open(zstd_path).map_err(install_io)?;
    let mut decoder = MultiFrameZstdDecoder::new(input);
    let mut output = File::create(tar_dest).map_err(install_io)?;
    let written = copy_bounded(&mut decoder, &mut output, max_bytes)?;
    output.flush().map_err(install_io)?;
    Ok(written)
}

fn has_windows_drive_prefix(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
