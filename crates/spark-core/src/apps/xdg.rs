use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::bplist::{MAX_PLIST_BYTES, read_capped_regular_file};
use super::index::AppEntry;
use super::localize::{ZH_DESKTOP_KEYS, extend_keywords, localized_desktop_names};

const FLATPAK_SYSTEM_APPS: &str = "/var/lib/flatpak/exports/share/applications";
const SNAP_SYSTEM_APPS: &str = "/var/lib/snapd/desktop/applications";

#[derive(Default)]
struct XdgSeen {
    desktop_ids: HashSet<String>,
    exec_keys: HashSet<String>,
}

pub(super) fn collect_xdg_apps() -> Vec<AppEntry> {
    collect_xdg_apps_in_dirs(&xdg_application_dirs())
}

pub(super) fn collect_xdg_apps_in_dirs(dirs: &[PathBuf]) -> Vec<AppEntry> {
    let mut entries = Vec::new();
    let mut seen = XdgSeen::default();
    for dir in dirs {
        scan_desktop_dir_dedup(dir, &mut seen, &mut entries);
    }
    entries
}

fn xdg_application_dirs() -> Vec<PathBuf> {
    linux_application_dirs(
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

pub(super) fn linux_application_dirs(
    data_home: Option<OsString>,
    data_dirs: Option<OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let base = application_dirs(data_home, data_dirs, home.clone());
    let mut dirs = Vec::new();
    let mut push_unique = |candidate: PathBuf| {
        if !dirs.contains(&candidate) {
            dirs.push(candidate);
        }
    };
    let mut base_iter = base.into_iter();
    if let Some(first) = base_iter.next() {
        push_unique(first);
    }
    if let Some(home) = home {
        push_unique(home.join(".local/share/flatpak/exports/share/applications"));
    }
    for dir in base_iter {
        push_unique(dir);
    }
    push_unique(PathBuf::from(FLATPAK_SYSTEM_APPS));
    push_unique(PathBuf::from(SNAP_SYSTEM_APPS));
    dirs
}

#[cfg(test)]
pub(super) fn scan_desktop_dir(dir: &Path, entries: &mut Vec<AppEntry>) {
    let mut seen = XdgSeen::default();
    scan_desktop_dir_dedup(dir, &mut seen, entries);
}

fn scan_desktop_dir_dedup(dir: &Path, seen: &mut XdgSeen, entries: &mut Vec<AppEntry>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|item| item.path()).collect();
    paths.sort();
    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(".desktop") {
            continue;
        }
        if seen.desktop_ids.contains(name) {
            continue;
        }
        let Some(bytes) = read_capped_regular_file(&path, MAX_PLIST_BYTES) else {
            continue;
        };
        seen.desktop_ids.insert(name.to_owned());
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let fields = desktop_fields(&text);
        let Some(entry) = parse_desktop_entry(&path, &fields) else {
            continue;
        };
        if let Some(exec_key) = fields
            .get("Exec")
            .and_then(|raw| normalize_desktop_exec(raw))
            && !seen.exec_keys.insert(exec_key)
        {
            continue;
        }
        entries.push(entry);
    }
}

fn parse_desktop_entry(path: &Path, fields: &HashMap<String, String>) -> Option<AppEntry> {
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
    extend_keywords(&mut keywords, name, localized_desktop_names(fields));
    let bundle_id = fields
        .get("X-Flatpak")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            path.file_stem()
                .and_then(|s| s.to_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });
    Some(AppEntry {
        name: name.to_string(),
        path: path.to_string_lossy().into_owned(),
        bundle_id,
        is_setting: has_settings_category(fields.get("Categories")),
        keywords,
    })
}

/// Normalizes a Desktop Entry `Exec=` string for cross-source deduplication.
pub(super) fn normalize_desktop_exec(raw: &str) -> Option<String> {
    let tokens = tokenize_exec(raw);
    let mut iter = tokens.into_iter().peekable();
    if iter.peek().is_some_and(|t| exec_basename(t) == "env") {
        iter.next();
    }
    while iter.peek().is_some_and(|t| is_env_assignment(t)) {
        iter.next();
    }
    let program = iter.next()?;
    let base = exec_basename(&program);
    if base.is_empty() {
        return None;
    }
    let args: Vec<String> = iter.filter(|arg| !is_desktop_field_code(arg)).collect();
    if base == "flatpak" && args.first().is_some_and(|a| a == "run") {
        let mut command_override = None;
        let mut app_id = None;
        let mut trailing_args = Vec::new();
        let mut rest = args.iter().skip(1);
        while let Some(arg) = rest.next() {
            if app_id.is_some() {
                trailing_args.push(arg.as_str());
                continue;
            }
            if let Some(cmd) = arg.strip_prefix("--command=") {
                command_override = Some(cmd.to_string());
            } else if arg == "--command" {
                command_override = rest.next().cloned();
            } else if matches!(
                arg.as_str(),
                "--branch" | "--arch" | "--installation" | "--commit"
            ) {
                let _ = rest.next();
            } else if !arg.starts_with('-') {
                app_id = Some(arg.clone());
            }
        }
        if let Some(app_id) = app_id {
            let mut key = match command_override {
                Some(cmd) => format!("flatpak:{app_id}:{cmd}"),
                None => format!("flatpak:{app_id}"),
            };
            if !trailing_args.is_empty() {
                key.push('\0');
                key.push_str(&trailing_args.join("\0"));
            }
            return Some(key);
        }
    }
    Some(if args.is_empty() {
        base.to_string()
    } else {
        format!("{base}\0{}", args.join("\0"))
    })
}

fn tokenize_exec(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    cur.push(next);
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
            }
        } else if ch == '\\' {
            if let Some(next) = chars.next() {
                cur.push(next);
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn exec_basename(token: &str) -> &str {
    token.rsplit('/').next().unwrap_or(token).trim()
}

fn is_env_assignment(token: &str) -> bool {
    let Some((lhs, _)) = token.split_once('=') else {
        return false;
    };
    !lhs.is_empty() && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_desktop_field_code(token: &str) -> bool {
    matches!(
        token,
        "%f" | "%F"
            | "%u"
            | "%U"
            | "%d"
            | "%D"
            | "%n"
            | "%N"
            | "%i"
            | "%c"
            | "%k"
            | "%v"
            | "%m"
            | "@@u"
            | "@@"
    )
}

pub(super) fn desktop_fields(text: &str) -> HashMap<String, String> {
    let mut in_entry = true;
    let mut fields = HashMap::with_capacity(12);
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
        if is_relevant_desktop_key(key) && !fields.contains_key(key) {
            fields.insert(key.to_string(), value.trim().to_string());
        }
    }
    fields
}

pub(super) fn desktop_entry_single_field<'a>(text: &'a str, target_key: &str) -> Option<&'a str> {
    let mut in_entry = true;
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
        if key.trim() == target_key {
            let trimmed = value.trim();
            return (!trimmed.is_empty()).then_some(trimmed);
        }
    }
    None
}

fn is_relevant_desktop_key(key: &str) -> bool {
    matches!(
        key,
        "Name"
            | "Type"
            | "Exec"
            | "NoDisplay"
            | "Hidden"
            | "Keywords"
            | "Categories"
            | "X-Flatpak"
            | "Icon"
    ) || ZH_DESKTOP_KEYS.contains(&key)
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
