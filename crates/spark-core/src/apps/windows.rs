use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::index::AppEntry;
use super::localize::extend_keywords;
use super::windows_parse::{parse_appx_manifest, parse_lnk_target, windows_file_stem};

const MAX_START_MENU_DEPTH: u8 = 4;
const MAX_EXE_SCAN_DEPTH: u8 = 2;
pub(super) const MAX_APP_METADATA_BYTES: u64 = 1024 * 1024;

const IGNORED_EXE_PREFIXES: &[&str] = &[
    "unins",
    "uninstall",
    "vc_redist",
    "vcredist",
    "dxsetup",
    "crashpad",
    "squirrel",
];
const IGNORED_EXE_NAMES: &[&str] = &[
    "update",
    "updater",
    "elevate",
    "helper",
    "createdump",
    "conhost",
];
const IGNORED_EXE_DIRS: &[&str] = &[
    "resources",
    "locales",
    "swiftshader",
    "__pycache__",
    "node_modules",
    "uninstall",
];

#[derive(Default)]
struct WindowsSeen {
    names: HashSet<String>,
    targets: HashSet<String>,
}

impl WindowsSeen {
    fn claim(&mut self, name: &str, target_stem: Option<&str>) -> bool {
        let name_key = name.trim().to_ascii_lowercase();
        if name_key.is_empty() || self.names.contains(&name_key) {
            return false;
        }
        if let Some(stem) = target_stem.map(str::trim).filter(|s| !s.is_empty()) {
            let stem_key = stem.to_ascii_lowercase();
            if self.targets.contains(&stem_key) {
                return false;
            }
            self.targets.insert(stem_key);
        }
        self.names.insert(name_key);
        true
    }
}

pub(super) fn collect_windows_apps() -> Vec<AppEntry> {
    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(dirs::data_dir);
    let program_data = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .or_else(|| cfg!(windows).then(|| PathBuf::from(r"C:\ProgramData")));
    let local_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(dirs::data_local_dir);
    let pf = std::env::var_os("ProgramFiles")
        .map(PathBuf::from)
        .or_else(|| cfg!(windows).then(|| PathBuf::from(r"C:\Program Files")));
    let pf_x86 = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from);
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .or_else(|| cfg!(windows).then(|| PathBuf::from(r"C:\Windows")));

    let start_dirs = windows_start_menu_dirs(appdata, program_data);
    let exe_dirs = windows_exe_dirs(local_data, pf.clone(), pf_x86);
    let appx_dirs = windows_appx_dirs(sys_root, pf);
    collect_windows_apps_from_roots(&start_dirs, &exe_dirs, &appx_dirs)
}

pub(super) fn windows_start_menu_dirs(
    appdata: Option<PathBuf>,
    program_data: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for base in [appdata, program_data].into_iter().flatten() {
        let dir = base
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

pub(super) fn windows_exe_dirs(
    local_app_data: Option<PathBuf>,
    program_files: Option<PathBuf>,
    program_files_x86: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(local) = local_app_data {
        dirs.push(local.join("Programs"));
        dirs.push(local.join("Microsoft").join("WindowsApps"));
    }
    for pf in [program_files, program_files_x86].into_iter().flatten() {
        if !dirs.contains(&pf) {
            dirs.push(pf);
        }
    }
    dirs
}

pub(super) fn windows_appx_dirs(
    system_root: Option<PathBuf>,
    program_files: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(sys) = system_root {
        dirs.push(sys.join("SystemApps"));
    }
    if let Some(pf) = program_files {
        dirs.push(pf.join("WindowsApps"));
    }
    dirs
}

pub(super) fn read_capped_bytes(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_APP_METADATA_BYTES)
        .read_to_end(&mut buf)
        .ok()?;
    Some(buf)
}

pub(super) fn read_capped_utf8(path: &Path) -> Option<String> {
    let bytes = read_capped_bytes(path)?;
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(err) => {
            let valid = err.utf8_error().valid_up_to();
            let mut raw = err.into_bytes();
            if raw.len() as u64 == MAX_APP_METADATA_BYTES && valid + 4 >= raw.len() {
                raw.truncate(valid);
                return String::from_utf8(raw).ok();
            }
            None
        }
    }
}

pub(super) fn collect_windows_apps_from_roots(
    start_menu_dirs: &[PathBuf],
    exe_dirs: &[PathBuf],
    appx_dirs: &[PathBuf],
) -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen = WindowsSeen::default();
    for dir in start_menu_dirs {
        scan_start_menu_tree(dir, MAX_START_MENU_DEPTH, &mut seen, &mut entries);
    }
    for dir in appx_dirs {
        for pkg_dir in sorted_dir_paths(dir) {
            if let Some(xml) = read_capped_utf8(&pkg_dir.join("AppxManifest.xml")) {
                for (entry, stem) in parse_appx_manifest(&pkg_dir, &xml) {
                    if seen.claim(&entry.name, stem.as_deref()) {
                        entries.push(entry);
                    }
                }
            }
        }
    }
    for dir in exe_dirs {
        scan_exe_tree(dir, MAX_EXE_SCAN_DEPTH, &mut seen, &mut entries);
    }
    entries
}

fn sorted_dir_paths(dir: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|item| item.path()).collect();
    paths.sort();
    paths
}

fn scan_start_menu_tree(
    dir: &Path,
    depth: u8,
    seen: &mut WindowsSeen,
    entries: &mut Vec<AppEntry>,
) {
    for path in sorted_dir_paths(dir) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if depth > 0 && !is_uninstaller_label(name) {
                scan_start_menu_tree(&path, depth - 1, seen, entries);
            }
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if (ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("appref-ms"))
            && let Some((entry, stem)) = load_shortcut_entry(&path)
            && seen.claim(&entry.name, stem.as_deref())
        {
            entries.push(entry);
        }
    }
}

fn load_shortcut_entry(path: &Path) -> Option<(AppEntry, Option<String>)> {
    let stem = path.file_stem()?.to_string_lossy().trim().to_string();
    if stem.is_empty() || is_uninstaller_label(&stem) {
        return None;
    }
    let target = read_capped_bytes(path).and_then(|b| parse_lnk_target(&b));
    let target_stem = target
        .as_deref()
        .and_then(windows_file_stem)
        .map(ToOwned::to_owned);
    if target_stem.as_deref().is_some_and(is_ignored_exe_stem) {
        return None;
    }
    let mut keywords = Vec::new();
    let mut aliases = Vec::new();
    if let Some(exe) = &target_stem {
        aliases.push(exe.clone());
    }
    if let Some(folder) = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .filter(|f| !f.eq_ignore_ascii_case("Programs"))
    {
        aliases.push(folder.to_string());
    }
    extend_keywords(&mut keywords, &stem, aliases);
    let is_setting = stem.eq_ignore_ascii_case("Control Panel")
        || stem.eq_ignore_ascii_case("Windows Settings")
        || target_stem
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("control"));
    Some((
        AppEntry {
            name: stem,
            path: path.to_string_lossy().into_owned(),
            bundle_id: target,
            is_setting,
            keywords,
        },
        target_stem,
    ))
}

fn scan_exe_tree(dir: &Path, depth: u8, seen: &mut WindowsSeen, entries: &mut Vec<AppEntry>) {
    for path in sorted_dir_paths(dir) {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if depth > 0
                && !IGNORED_EXE_DIRS
                    .iter()
                    .any(|s| name.eq_ignore_ascii_case(s))
            {
                scan_exe_tree(&path, depth - 1, seen, entries);
            }
            continue;
        }
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()).map(str::trim) else {
            continue;
        };
        if stem.is_empty() || is_ignored_exe_stem(stem) || !seen.claim(stem, Some(stem)) {
            continue;
        }
        let mut keywords = Vec::new();
        if let Some(parent) = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|p| {
                !p.eq_ignore_ascii_case("Programs") && !p.eq_ignore_ascii_case("WindowsApps")
            })
        {
            extend_keywords(&mut keywords, stem, [parent.to_string()]);
        }
        entries.push(AppEntry {
            name: stem.to_string(),
            path: path.to_string_lossy().into_owned(),
            bundle_id: None,
            is_setting: false,
            keywords,
        });
    }
}

fn is_uninstaller_label(label: &str) -> bool {
    let lower = label.trim().to_ascii_lowercase();
    lower == "uninstall"
        || lower.starts_with("uninstall ")
        || lower.ends_with(" uninstaller")
        || lower.starts_with("remove ")
}

fn is_ignored_exe_stem(stem: &str) -> bool {
    let lower = stem.trim().to_ascii_lowercase();
    IGNORED_EXE_NAMES.contains(&lower.as_str())
        || IGNORED_EXE_PREFIXES.iter().any(|p| lower.starts_with(p))
}
