use std::path::{Path, PathBuf};

use super::index::AppEntry;
use super::localize::{extend_keywords, localized_bundle_names, plist_value, read_info_plist};

pub(super) fn collect_macos_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for root in macos_app_roots(dirs::home_dir()) {
        scan_bundle_tree(&root, 1, &mut entries);
    }
    if let Some(entry) = load_bundle(Path::new("/System/Library/CoreServices/Finder.app")) {
        entries.push(entry);
    }
    scan_bundle_tree(
        Path::new("/System/Library/PreferencePanes"),
        1,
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
        roots.push(home.join("Applications"));
    }
    roots
}

pub(super) fn scan_bundle_tree(root: &Path, remaining_depth: u8, entries: &mut Vec<AppEntry>) {
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    for item in read.flatten() {
        visit_bundle_child(item.path(), remaining_depth, entries);
    }
}

fn visit_bundle_child(path: PathBuf, remaining_depth: u8, entries: &mut Vec<AppEntry>) {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return;
    };
    if name.starts_with('.') {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(&path) else {
        return;
    };
    if is_bundle_name(&name) {
        if let Some(entry) = load_bundle(&path) {
            entries.push(entry);
        }
        return;
    }
    if meta.file_type().is_symlink() || !meta.is_dir() || remaining_depth == 0 {
        return;
    }
    scan_bundle_tree(&path, remaining_depth - 1, entries);
}

fn is_bundle_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".app") || lower.ends_with(".prefpane")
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
    let xml = read_info_plist(path);
    let mut names = Vec::new();
    for key in ["CFBundleIconFile", "CFBundleIconName"] {
        let Some(value) = plist_value(xml.as_deref(), key) else {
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
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let xml = read_info_plist(path);
    let name = plist_value(xml.as_deref(), "CFBundleDisplayName")
        .or_else(|| plist_value(xml.as_deref(), "CFBundleName"))
        .unwrap_or(stem);
    let bundle_id = plist_value(xml.as_deref(), "CFBundleIdentifier");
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
