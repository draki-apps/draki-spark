use std::path::{Component, Path, PathBuf, Prefix};

use anyhow::Context;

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
/// The returned path is what scope checks compare against. Following the
/// symlink here is what stops a link inside an allowed root from escaping.
pub(crate) fn resolve_path(path: &Path) -> anyhow::Result<(PathBuf, bool)> {
    let lexical = lexical_absolute(&make_absolute(path)?)?;
    if lexical.symlink_metadata().is_ok() {
        let canonical = lexical
            .canonicalize()
            .with_context(|| format!("canonicalize {}", lexical.display()))?;
        return Ok((canonical, true));
    }
    let mut pending = Vec::new();
    let mut cursor = lexical.clone();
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
            let mut resolved = parent
                .canonicalize()
                .with_context(|| format!("canonicalize {}", parent.display()))?;
            for part in pending.iter().rev() {
                resolved.push(part);
            }
            return Ok((resolved, false));
        }
        cursor = parent.to_path_buf();
    }
}

pub(crate) fn join_relative(root: &Path, rel: &str) -> anyhow::Result<PathBuf> {
    if rel.is_empty() || rel.as_bytes().contains(&0) {
        anyhow::bail!("invalid relative scope");
    }
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        anyhow::bail!("scope path must be relative");
    }
    for component in rel_path.components() {
        match component {
            Component::Normal(part) if !part.is_empty() && part != ".." => {}
            Component::CurDir => {}
            _ => anyhow::bail!("path traversal"),
        }
    }
    Ok(root.join(rel_path))
}

pub(crate) fn is_credential_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    name == "webdav.json" || name == "kv.json"
}

pub(crate) fn is_explicit_config_credential(rel: &str) -> bool {
    let rel = rel.to_ascii_lowercase();
    rel == "webdav.json" || rel == "kv.json"
}
