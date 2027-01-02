use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Result, bail};

/// Upper bound on direct batch-action slices to prevent accidental unbounded OS argv spawns.
const MAX_BATCH_ACTION_PATHS: usize = 4096;

/// Pre-normalized path plus optional canonical target computed outside [`super::FileBuffer`] locks.
pub(super) struct PathProbe {
    pub(super) normalized: PathBuf,
    canonical: Option<PathBuf>,
}

impl PathProbe {
    pub(super) fn new(path: &Path) -> Option<Self> {
        let normalized = lexical_absolute(path)?;
        let canonical = fs::canonicalize(&normalized).ok();
        Some(Self {
            normalized,
            canonical,
        })
    }

    pub(super) fn matches(&self, existing: &Path) -> bool {
        if existing == self.normalized {
            return true;
        }
        let Some(ref target_canon) = self.canonical else {
            return false;
        };
        fs::canonicalize(existing).ok().as_deref() == Some(target_canon.as_path())
    }
}

pub(super) fn has_interior_nul(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().contains(&0)
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy().as_bytes().contains(&0)
    }
}

pub(super) fn lexical_absolute(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() || has_interior_nul(path) {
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
    (!normalized.as_os_str().is_empty()).then_some(normalized)
}

pub(super) fn expand_home(path: &Path) -> PathBuf {
    let Some(raw) = path.to_str() else {
        return path.to_path_buf();
    };
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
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
    left == right
        || matches!(
            (fs::canonicalize(left), fs::canonicalize(right)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Validates and de-duplicates a slice of batch action paths in insertion order.
pub(super) fn dedup_batch_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    if paths.len() > MAX_BATCH_ACTION_PATHS {
        bail!(
            "batch action exceeds maximum path count ({} > {MAX_BATCH_ACTION_PATHS})",
            paths.len()
        );
    }
    let mut unique: Vec<PathBuf> = Vec::with_capacity(paths.len());
    for raw in paths {
        if has_interior_nul(raw) {
            bail!("file buffer path contains an interior NUL byte");
        }
        let Some(norm) = lexical_absolute(raw) else {
            continue;
        };
        if !unique.iter().any(|existing| existing == &norm) {
            unique.push(norm);
        }
    }
    Ok(unique)
}
