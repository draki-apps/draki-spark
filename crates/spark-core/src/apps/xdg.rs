use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::index::AppEntry;
use super::localize::{extend_keywords, localized_desktop_names};

pub(super) fn collect_xdg_apps() -> Vec<AppEntry> {
    let mut entries = Vec::new();
    for dir in xdg_application_dirs() {
        scan_desktop_dir(&dir, &mut entries);
    }
    entries
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    application_dirs(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("XDG_DATA_DIRS"),
        dirs::home_dir(),
    )
}

pub(super) fn application_dirs(
    data_home: Option<OsString>,
    data_dirs: Option<OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(data_home) = data_home {
        dirs.push(PathBuf::from(data_home).join("applications"));
    } else if let Some(home) = home {
        dirs.push(home.join(".local/share/applications"));
    }
    if let Some(data_dirs) = data_dirs {
        for dir in std::env::split_paths(&data_dirs) {
            dirs.push(dir.join("applications"));
        }
    } else {
        dirs.push(PathBuf::from("/usr/share/applications"));
        dirs.push(PathBuf::from("/usr/local/share/applications"));
    }
    dirs
}

pub(super) fn scan_desktop_dir(dir: &Path, entries: &mut Vec<AppEntry>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for item in read.flatten() {
        let path = item.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_dir() || path.is_dir() {
            continue;
        }
        let Some(name) = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
        else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(".desktop") {
            continue;
        }
        if let Some(entry) = load_desktop_file(&path) {
            entries.push(entry);
        }
    }
}

fn load_desktop_file(path: &Path) -> Option<AppEntry> {
    let text = std::fs::read_to_string(path).ok()?;
    let fields = desktop_fields(&text);
    if flag_true(fields.get("NoDisplay")) || flag_true(fields.get("Hidden")) {
        return None;
    }
    if let Some(kind) = fields.get("Type")
        && !kind.eq_ignore_ascii_case("Application")
    {
        return None;
    }
    let name = fields.get("Name")?.trim();
    if name.is_empty() {
        return None;
    }
    let mut keywords = desktop_keywords(fields.get("Keywords"));
    extend_keywords(&mut keywords, name, localized_desktop_names(&fields));
    Some(AppEntry {
        name: name.to_string(),
        path: path.to_string_lossy().into_owned(),
        bundle_id: None,
        is_setting: has_settings_category(fields.get("Categories")),
        keywords,
    })
}

fn desktop_fields(text: &str) -> HashMap<String, String> {
    let mut in_entry = true;
    let mut fields = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            in_entry = &line[1..line.len() - 1] == "Desktop Entry";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || fields.contains_key(key) {
            continue;
        }
        fields.insert(key.to_string(), value.trim().to_string());
    }
    fields
}

fn flag_true(value: Option<&String>) -> bool {
    value.is_some_and(|value| value.eq_ignore_ascii_case("true"))
}

fn has_settings_category(value: Option<&String>) -> bool {
    value.is_some_and(|raw| {
        raw.split(';')
            .any(|token| token.trim().eq_ignore_ascii_case("Settings"))
    })
}

fn desktop_keywords(value: Option<&String>) -> Vec<String> {
    value
        .map(|raw| {
            raw.split(';')
                .map(str::trim)
                .filter(|token| !token.is_empty())
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
