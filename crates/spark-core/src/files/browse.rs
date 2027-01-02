use std::path::{Component, Path, PathBuf};

use crate::model::{SearchItem, TriggerBadge, TriggerKind};
use crate::pinyin::MatchMode;

use super::{
    MAX_BROWSE_ENTRIES, ScoredName, cmp_ignore_case, effective_home_dir, is_windows_drive_path,
    is_windows_drive_root, is_windows_unc_path, normalize_windows_key, rank_scored_with_pin,
    score_paths,
};

pub(super) fn files_badge(keyword: &str) -> TriggerBadge {
    TriggerBadge {
        kind: TriggerKind::Files,
        keyword: keyword.to_string(),
        label: "Files".to_string(),
        icon_key: "folder".to_string(),
        accent_hex: "#0A84FF".to_string(),
        placeholder: "Search files".to_string(),
        plugin_id: None,
    }
}

pub(super) fn browse_target(raw: &str) -> (PathBuf, String, bool) {
    let expanded = expand_home(raw);
    if raw == "~" || raw.ends_with('/') || raw.ends_with('\\') {
        return (normalize_browse_dir(&expanded), String::new(), false);
    }
    let (parent, prefix) = split_final_component(&expanded);
    let show_hidden = prefix.starts_with('.');
    (parent, prefix, show_hidden)
}

fn normalize_browse_dir(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if is_windows_drive_root(&text) {
        let drive = text.as_bytes()[0] as char;
        let sep = if text.contains('\\') && !text.contains('/') {
            '\\'
        } else {
            '/'
        };
        return PathBuf::from(format!("{drive}:{sep}"));
    }
    if is_windows_unc_path(&text) {
        let trimmed = text.trim_end_matches(['/', '\\']);
        if trimmed.len() >= 3 {
            return PathBuf::from(trimmed);
        }
        return path.to_path_buf();
    }
    if is_windows_drive_path(&text) && text.contains('\\') && !cfg!(windows) {
        return PathBuf::from(text.trim_end_matches(['/', '\\']));
    }
    normalize_lexical(path)
}

pub(super) fn split_final_component(expanded: &Path) -> (PathBuf, String) {
    // `Path::components` drops a trailing `.`, which is exactly the hidden-file prefix.
    let text = expanded.to_string_lossy();
    let Some((parent, name)) = text.rsplit_once(['/', '\\']) else {
        return (PathBuf::from("."), text.into_owned());
    };
    let parent_buf = if parent.is_empty() {
        PathBuf::from("/")
    } else if parent == "\\" && text.starts_with(r"\\") {
        PathBuf::from(r"\\")
    } else if parent.len() == 2
        && parent.as_bytes()[0].is_ascii_alphabetic()
        && parent.as_bytes()[1] == b':'
    {
        let sep = if text.as_bytes().get(2) == Some(&b'\\') {
            '\\'
        } else {
            '/'
        };
        if sep == '\\' && !cfg!(windows) {
            // Keep forward slash root when input was `C:/foo` (sep == '/'), backslash for `C:\foo`.
            return (PathBuf::from(format!("{parent}\\")), name.to_string());
        }
        PathBuf::from(format!("{parent}{sep}"))
    } else {
        PathBuf::from(parent)
    };
    (normalize_browse_dir(&parent_buf), name.to_string())
}

pub(super) fn expand_home(raw: &str) -> PathBuf {
    if raw == "~" {
        return effective_home_dir().unwrap_or_else(|| PathBuf::from("~"));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = effective_home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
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
                Some(Component::CurDir | Component::RootDir | Component::Prefix(_)) => {}
            },
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

pub(super) fn list_directory(
    dir: &Path,
    prefix: &str,
    show_hidden: bool,
    limit: usize,
    pin_path: Option<&Path>,
) -> Vec<SearchItem> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let needle = prefix.trim();
    let pin_keys = pin_match_keys(pin_path);
    if needle.is_empty() {
        let mut found = Vec::new();
        let mut saw_pin = pin_keys.is_empty();
        for (scanned, entry) in read.flatten().enumerate() {
            if scanned >= MAX_BROWSE_ENTRIES {
                break;
            }
            let raw_name = entry.file_name();
            let name = raw_name.to_string_lossy();
            if name == "." || name == ".." {
                continue;
            }
            let path = entry.path();
            let pinned = !pin_keys.is_empty() && path_matches_pin(&path, &pin_keys);
            if pinned {
                saw_pin = true;
            }
            if name.starts_with('.') && !show_hidden && !pinned {
                continue;
            }
            let is_dir = path.is_dir();
            found.push((name.into_owned(), path, is_dir));
        }
        if !saw_pin
            && let Some(pin) = pin_path
            && pin.parent().is_some_and(|parent| parent == dir)
            && pin.exists()
            && let Some(pin_name) = pin.file_name()
        {
            found.push((
                pin_name.to_string_lossy().into_owned(),
                pin.to_path_buf(),
                pin.is_dir(),
            ));
        }
        found.sort_by(|left, right| {
            right
                .2
                .cmp(&left.2)
                .then_with(|| cmp_ignore_case(&left.0, &right.0).then_with(|| left.0.cmp(&right.0)))
        });
        retain_limit_with_pin(&mut found, limit, |entry| {
            path_matches_pin(&entry.1, &pin_keys)
        });
        return score_paths(found);
    }

    let mut ranked = Vec::new();
    for (scanned, entry) in read.flatten().enumerate() {
        if scanned >= MAX_BROWSE_ENTRIES {
            break;
        }
        let raw_name = entry.file_name();
        let name = raw_name.to_string_lossy();
        if name == "." || name == ".." {
            continue;
        }
        let path = entry.path();
        let pinned = !pin_keys.is_empty() && path_matches_pin(&path, &pin_keys);
        if name.starts_with('.') && !show_hidden && !pinned {
            continue;
        }
        let name = name.into_owned();
        let Some(class) = crate::pinyin::match_name(&name, needle, MatchMode::Browse) else {
            continue;
        };
        let is_dir = path.is_dir();
        ranked.push(ScoredName {
            class,
            name,
            path,
            is_dir,
        });
    }
    rank_scored_with_pin(ranked, limit, &pin_keys)
}

pub(super) fn pin_match_keys(pin_path: Option<&Path>) -> Vec<PathBuf> {
    let Some(pin_path) = pin_path else {
        return Vec::new();
    };
    let mut keys = vec![normalize_compare_key(pin_path)];
    if let Ok(canonical) = std::fs::canonicalize(pin_path) {
        let key = normalize_compare_key(&canonical);
        if key != keys[0] {
            keys.push(key);
        }
    }
    keys
}

pub(super) fn normalize_compare_key(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if is_windows_drive_path(&raw) || is_windows_unc_path(&raw) {
        return PathBuf::from(normalize_windows_key(&raw));
    }
    let lexical = normalize_lexical(path);
    let text = lexical.to_string_lossy();
    if text == "/" {
        return PathBuf::from("/");
    }
    PathBuf::from(text.trim_end_matches(['/', '\\']))
}

pub(super) fn path_matches_pin(path: &Path, keys: &[PathBuf]) -> bool {
    if keys.is_empty() {
        return false;
    }
    let key = normalize_compare_key(path);
    if keys.iter().any(|candidate| candidate == &key) {
        return true;
    }
    let Some(pin_name) = keys.first().and_then(|key| key.file_name()) else {
        return false;
    };
    if path.file_name() != Some(pin_name) {
        return false;
    }
    std::fs::canonicalize(path).ok().is_some_and(|canonical| {
        let key = normalize_compare_key(&canonical);
        keys.iter().any(|candidate| candidate == &key)
    })
}

pub(super) fn retain_limit_with_pin<T>(
    items: &mut Vec<T>,
    limit: usize,
    mut is_pin: impl FnMut(&T) -> bool,
) {
    if limit == 0 {
        items.clear();
        return;
    }
    if items.len() <= limit {
        return;
    }
    if let Some(pin_index) = items.iter().position(&mut is_pin)
        && pin_index >= limit
    {
        items.swap(pin_index, limit);
        items.truncate(limit + 1);
        return;
    }
    items.truncate(limit);
}
