use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::index::AppEntry;
use super::localize::{extend_keywords, localized_bundle_names, read_info_plist_doc};

#[derive(Default)]
pub(super) struct MacosSeen {
    bundle_paths: HashSet<PathBuf>,
    unmaterialized_real: Vec<PathBuf>,
    canonical_targets: HashSet<PathBuf>,
}

impl MacosSeen {
    fn claim_bundle(&mut self, path: &Path, is_symlink: bool) -> bool {
        if !self.bundle_paths.insert(path.to_path_buf()) {
            return false;
        }
        if !is_symlink {
            self.unmaterialized_real.push(path.to_path_buf());
            return true;
        }
        for real in self.unmaterialized_real.drain(..) {
            if let Ok(canon) = std::fs::canonicalize(&real) {
                self.canonical_targets.insert(canon);
            }
        }
        let Ok(target) = std::fs::canonicalize(path) else {
            return false;
        };
        !self.bundle_paths.contains(&target) && self.canonical_targets.insert(target)
    }
}

pub(super) fn collect_macos_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen = MacosSeen::default();
    for root in macos_app_roots(dirs::home_dir()) {
        scan_bundle_tree_dedup(&root, 1, &mut seen, &mut entries);
    }
    let finder = Path::new("/System/Library/CoreServices/Finder.app");
    if let Ok(meta) = std::fs::symlink_metadata(finder)
        && seen.claim_bundle(finder, meta.file_type().is_symlink())
        && let Some(entry) = load_verified_bundle(finder)
    {
        entries.push(entry);
    }
    scan_bundle_tree_dedup(
        Path::new("/System/Library/PreferencePanes"),
        1,
        &mut seen,
        &mut entries,
    );
    entries
}

pub(super) fn macos_app_roots(home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = home {
        let user_apps = home.join("Applications");
        if !roots.contains(&user_apps) {
            roots.push(user_apps);
        }
    }
    roots
}

#[cfg(test)]
pub(super) fn scan_bundle_tree(root: &Path, remaining_depth: u8, entries: &mut Vec<AppEntry>) {
    let mut seen = MacosSeen::default();
    scan_bundle_tree_dedup(root, remaining_depth, &mut seen, entries);
}

pub(super) fn scan_bundle_tree_dedup(
    root: &Path,
    remaining_depth: u8,
    seen: &mut MacosSeen,
    entries: &mut Vec<AppEntry>,
) {
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|item| item.path()).collect();
    paths.sort();
    for path in paths {
        visit_bundle_child(path, remaining_depth, seen, entries);
    }
}

fn visit_bundle_child(
    path: PathBuf,
    remaining_depth: u8,
    seen: &mut MacosSeen,
    entries: &mut Vec<AppEntry>,
) {
    let Some(name) = path.file_name() else {
        return;
    };
    if is_hidden_os_name(name) {
        return;
    }
    let is_bundle = is_bundle_os_name(name);
    if !is_bundle && remaining_depth == 0 {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return;
    };
    let ft = meta.file_type();
    if is_bundle {
        if (ft.is_dir() || ft.is_symlink())
            && seen.claim_bundle(&path, ft.is_symlink())
            && let Some(entry) = load_verified_bundle(&path)
        {
            entries.push(entry);
        }
        return;
    }
    if ft.is_symlink() || !ft.is_dir() {
        return;
    }
    scan_bundle_tree_dedup(&path, remaining_depth - 1, seen, entries);
}

fn is_hidden_os_name(name: &OsStr) -> bool {
    name.as_encoded_bytes().first() == Some(&b'.')
}

fn is_bundle_os_name(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    has_ascii_suffix_ignore_case(bytes, b".app")
        || has_ascii_suffix_ignore_case(bytes, b".prefpane")
}

fn has_ascii_suffix_ignore_case(bytes: &[u8], suffix: &[u8]) -> bool {
    bytes.len() > suffix.len() && bytes[bytes.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

fn is_pref_pane(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("prefPane"))
}

/// Display name from `CFBundleDisplayName`, then `CFBundleName`, then the bundle stem.
pub fn bundle_display_name(path: &Path) -> Option<String> {
    load_bundle(path).map(|entry| entry.name)
}

/// Icon file or asset-catalog names declared by the bundle's `Info.plist`.
pub fn bundle_icon_candidates(path: &Path) -> Vec<String> {
    let doc = read_info_plist_doc(path);
    let mut names = Vec::new();
    for key in ["CFBundleIconFile", "CFBundleIconName"] {
        let Some(value) = doc.as_ref().and_then(|d| d.string(key)) else {
            continue;
        };
        if names
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&value))
        {
            continue;
        }
        names.push(value);
    }
    names
}

pub(super) fn load_bundle(path: &Path) -> Option<AppEntry> {
    if !path.exists() {
        return None;
    }
    load_verified_bundle(path)
}

fn load_verified_bundle(path: &Path) -> Option<AppEntry> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let doc = read_info_plist_doc(path);
    let name = doc
        .as_ref()
        .and_then(|d| d.string("CFBundleDisplayName"))
        .or_else(|| doc.as_ref().and_then(|d| d.string("CFBundleName")))
        .unwrap_or(stem);
    let bundle_id = doc.as_ref().and_then(|d| d.string("CFBundleIdentifier"));
    let mut keywords = bundle_keywords(bundle_id.as_deref());
    extend_keywords(&mut keywords, &name, localized_bundle_names(path));
    Some(AppEntry {
        name,
        path: path.to_string_lossy().into_owned(),
        bundle_id,
        is_setting: is_pref_pane(path),
        keywords,
    })
}

fn bundle_keywords(bundle_id: Option<&str>) -> Vec<String> {
    let Some(bundle_id) = bundle_id else {
        return Vec::new();
    };
    let mut keywords = vec![bundle_id.to_string()];
    if let Some(last) = bundle_id.rsplit('.').next()
        && last != bundle_id
        && !last.is_empty()
    {
        keywords.push(last.to_string());
    }
    keywords
}
