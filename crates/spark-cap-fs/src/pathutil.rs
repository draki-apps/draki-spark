use std::path::{Component, Path, PathBuf, Prefix};

use anyhow::Context;

const MAX_SYMLINK_HOPS: usize = 32;

pub(crate) fn is_allowed_disk_prefix(prefix: Prefix<'_>) -> bool {
    matches!(prefix, Prefix::Disk(_) | Prefix::VerbatimDisk(_))
}

pub(crate) fn has_nul(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().contains(&0)
    }
    #[cfg(not(unix))]
    {
        path.to_str().is_some_and(|text| text.contains('\0'))
    }
}

/// Rejects NTFS Alternate Data Stream colons (`file.txt:stream`) in normal components.
pub(crate) fn has_ntfs_stream_colon(component: &str) -> bool {
    component.contains(':')
}

/// Reject `..` and NUL, and produce an absolute path with `.` removed.
pub(crate) fn lexical_absolute(path: &Path) -> anyhow::Result<PathBuf> {
    if has_nul(path) {
        anyhow::bail!("path contains a NUL byte");
    }
    if !path.is_absolute() {
        anyhow::bail!("path must be absolute");
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                if !is_allowed_disk_prefix(prefix.kind()) {
                    anyhow::bail!("unsupported path prefix");
                }
                out.push(component.as_os_str());
            }
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => anyhow::bail!("path traversal"),
            Component::Normal(part) => {
                if part.is_empty() || part == ".." {
                    anyhow::bail!("path traversal");
                }
                if cfg!(windows) && part.to_str().is_some_and(has_ntfs_stream_colon) {
                    anyhow::bail!("alternate data streams are not allowed");
                }
                out.push(part);
            }
        }
    }
    if !out.is_absolute() {
        anyhow::bail!("path must be absolute");
    }
    Ok(out)
}

pub(crate) fn make_absolute(path: &Path) -> anyhow::Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()
            .context("current directory is unavailable")?
            .join(path))
    }
}

/// Canonicalize `path`, or the nearest existing ancestor when the tail is new.
///
/// Dangling symlinks are expanded (bounded by `MAX_SYMLINK_HOPS`) so a dangling
/// link inside an allowed root pointing outside is rejected by scope comparison
/// before any directory creation or write can occur.
pub(crate) fn resolve_path(path: &Path) -> anyhow::Result<(PathBuf, bool)> {
    let lexical = lexical_absolute(&make_absolute(path)?)?;
    resolve_with_hops(&lexical, 0)
}

fn resolve_with_hops(lexical: &Path, hops: usize) -> anyhow::Result<(PathBuf, bool)> {
    if hops > MAX_SYMLINK_HOPS {
        anyhow::bail!("too many symlink levels resolving {}", lexical.display());
    }
    if let Ok(meta) = lexical.symlink_metadata() {
        match lexical.canonicalize() {
            Ok(canonical) => return Ok((canonical, true)),
            Err(err)
                if err.kind() == std::io::ErrorKind::NotFound && meta.file_type().is_symlink() =>
            {
                let target = std::fs::read_link(lexical)
                    .with_context(|| format!("read symlink {}", lexical.display()))?;
                let parent = lexical
                    .parent()
                    .with_context(|| format!("cannot resolve {}", lexical.display()))?;
                let next = resolve_symlink_target(parent, &target)?;
                return resolve_with_hops(&next, hops + 1);
            }
            Err(err) => {
                return Err(err).with_context(|| format!("canonicalize {}", lexical.display()));
            }
        }
    }
    let mut pending = Vec::new();
    let mut cursor = lexical.to_path_buf();
    loop {
        let Some(parent) = cursor.parent() else {
            anyhow::bail!("cannot resolve {}", lexical.display());
        };
        if parent == cursor {
            anyhow::bail!("cannot resolve {}", lexical.display());
        }
        let Some(name) = cursor.file_name() else {
            anyhow::bail!("cannot resolve {}", lexical.display());
        };
        pending.push(name.to_os_string());
        if parent.symlink_metadata().is_ok() {
            let (mut resolved, _) = resolve_with_hops(parent, hops)?;
            for part in pending.iter().rev() {
                resolved.push(part);
            }
            return Ok((resolved, false));
        }
        cursor = parent.to_path_buf();
    }
}

fn resolve_symlink_target(base_dir: &Path, target: &Path) -> anyhow::Result<PathBuf> {
    if has_nul(target) {
        anyhow::bail!("symlink target contains a NUL byte");
    }
    let joined = if target.is_absolute() {
        target.to_path_buf()
    } else {
        base_dir.join(target)
    };
    let mut out = PathBuf::new();
    let mut normal_depth = 0usize;
    for component in joined.components() {
        match component {
            Component::Prefix(prefix) => {
                if !is_allowed_disk_prefix(prefix.kind()) {
                    anyhow::bail!("unsupported path prefix");
                }
                out.push(component.as_os_str());
            }
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_depth > 0 {
                    out.pop();
                    normal_depth -= 1;
                }
            }
            Component::Normal(part) => {
                if cfg!(windows) && part.to_str().is_some_and(has_ntfs_stream_colon) {
                    anyhow::bail!("alternate data streams are not allowed");
                }
                out.push(part);
                normal_depth += 1;
            }
        }
    }
    if !out.is_absolute() {
        anyhow::bail!("resolved symlink path must be absolute");
    }
    Ok(out)
}

pub(crate) fn join_relative(root: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    if rel.is_empty() || rel.as_bytes().contains(&0) {
        anyhow::bail!("invalid relative scope");
    }
    if rel.starts_with('/') || rel.starts_with('\\') {
        anyhow::bail!("scope path must be relative");
    }
    let normalized = rel.replace('\\', "/");
    let rel_path = Path::new(&normalized);
    if rel_path.is_absolute() {
        anyhow::bail!("scope path must be relative");
    }
    let mut out = root.to_path_buf();
    let mut pushed = false;
    for component in rel_path.components() {
        match component {
            Component::Normal(part) if !part.is_empty() && part != ".." => {
                if part.to_str().is_some_and(has_ntfs_stream_colon) {
                    anyhow::bail!("invalid relative scope");
                }
                out.push(part);
                pushed = true;
            }
            Component::CurDir => {}
            _ => anyhow::bail!("path traversal"),
        }
    }
    if !pushed {
        anyhow::bail!("invalid relative scope");
    }
    Ok(out)
}

pub(crate) fn path_starts_with_for_host(candidate: &Path, root: &Path) -> bool {
    if cfg!(windows)
        && let (Some(cand_str), Some(root_str)) = (candidate.to_str(), root.to_str())
    {
        return windows_path_starts_with(cand_str, root_str);
    }
    candidate.starts_with(root)
}

pub(crate) fn path_eq_for_host(left: &Path, right: &Path) -> bool {
    if cfg!(windows)
        && let (Some(left_str), Some(right_str)) = (left.to_str(), right.to_str())
    {
        return windows_path_eq(left_str, right_str);
    }
    left == right
}

/// Normalizes Windows verbatim disk prefixes (`\\?\C:\...` <-> `C:\...`), slashes,
/// trailing Win32 dots/spaces, and case-insensitive segment comparison.
pub(crate) fn windows_path_starts_with(candidate: &str, root: &str) -> bool {
    let Some(cand_parts) = windows_disk_segments(candidate) else {
        return false;
    };
    let Some(root_parts) = windows_disk_segments(root) else {
        return false;
    };
    cand_parts.len() >= root_parts.len() && cand_parts[..root_parts.len()] == root_parts[..]
}

pub(crate) fn windows_path_eq(left: &str, right: &str) -> bool {
    match (windows_disk_segments(left), windows_disk_segments(right)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn windows_disk_segments(raw: &str) -> Option<Vec<String>> {
    let stripped = raw
        .strip_prefix(r"\\?\")
        .or_else(|| raw.strip_prefix("//?/"))
        .unwrap_or(raw);
    let bytes = stripped.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let after_colon = &stripped[2..];
    if !after_colon.is_empty() && !after_colon.starts_with('\\') && !after_colon.starts_with('/') {
        return None;
    }
    let mut segments = vec![format!("{}:", (bytes[0] as char).to_ascii_uppercase())];
    for seg in after_colon.split(['\\', '/']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || has_ntfs_stream_colon(seg) {
            return None;
        }
        let cleaned = seg.trim_end_matches(['.', ' ']);
        if cleaned.is_empty() {
            return None;
        }
        segments.push(cleaned.to_lowercase());
    }
    Some(segments)
}

pub(crate) fn is_credential_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    is_credential_name(name)
}

pub(crate) fn is_credential_name(raw_name: &str) -> bool {
    let base = raw_name.split(':').next().unwrap_or(raw_name);
    let trimmed = base.trim_end_matches(['.', ' ']);
    trimmed.eq_ignore_ascii_case("webdav.json") || trimmed.eq_ignore_ascii_case("kv.json")
}

pub(crate) fn is_explicit_config_credential(rel: &str) -> bool {
    let trimmed = rel.trim_matches(['/', '\\']);
    trimmed.eq_ignore_ascii_case("webdav.json") || trimmed.eq_ignore_ascii_case("kv.json")
}
