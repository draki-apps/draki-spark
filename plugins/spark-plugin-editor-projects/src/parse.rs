//! Recent-project parsers for editor storage files.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorKind {
    VsCode,
    Cursor,
    Windsurf,
    Zed,
    JetBrains,
}

impl EditorKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Cursor => "Cursor",
            Self::Windsurf => "Windsurf",
            Self::Zed => "Zed",
            Self::JetBrains => "JetBrains",
        }
    }

    pub fn app_name(self) -> &'static str {
        match self {
            Self::VsCode => "Visual Studio Code",
            Self::Cursor => "Cursor",
            Self::Windsurf => "Windsurf",
            Self::Zed => "Zed",
            Self::JetBrains => "IntelliJ IDEA",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub editor: EditorKind,
    pub path: PathBuf,
    pub mtime_ms: u64,
    pub recent_rank: usize,
}

pub fn collect_storage_paths(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    // Prioritize VS Code / Cursor / Windsurf MRU `openedPathsList.entries` before general fallback keys.
    if let Some(entries) = value
        .get("openedPathsList")
        .and_then(|list| list.get("entries"))
    {
        walk(entries, &mut paths);
    }
    walk(&value, &mut paths);
    dedup_strings(paths)
}

fn dedup_strings(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

fn walk(value: &serde_json::Value, paths: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                if is_path_key(key)
                    && let Some(path) = child.as_str()
                {
                    paths.push(path.to_owned());
                }
                walk(child, paths);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                walk(child, paths);
            }
        }
        _ => {}
    }
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "folderUri" | "configURI" | "configUri" | "folder" | "workspace" | "configURIPath"
    )
}

pub fn parse_zed_cell(cell: &str) -> Vec<String> {
    let trimmed = cell.trim();
    if trimmed.starts_with('[')
        && let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed)
    {
        return values
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect();
    }
    trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

#[derive(Deserialize)]
struct JetEntry {
    #[serde(default)]
    path: String,
    #[serde(default, alias = "activationTimestamp", alias = "timestamp")]
    timestamp: u64,
}

#[cfg(test)]
pub fn parse_jetbrains(text: &str) -> Vec<String> {
    parse_jetbrains_with_home(text, None)
}

#[cfg(test)]
pub fn parse_jetbrains_with_home(text: &str, home: Option<&str>) -> Vec<String> {
    parse_jetbrains_timed_with_home(text, home)
        .into_iter()
        .map(|(path, _)| path)
        .collect()
}

pub fn parse_jetbrains_timed_with_home(text: &str, home: Option<&str>) -> Vec<(String, u64)> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return Vec::new();
        };
        let mut entries_out = Vec::new();
        if let Some(entries) = value.get("recentPaths").and_then(|entry| entry.as_array()) {
            for entry in entries {
                if let Ok(parsed) = serde_json::from_value::<JetEntry>(entry.clone()) {
                    if !parsed.path.is_empty() {
                        entries_out.push((expand_user_home(&parsed.path, home), parsed.timestamp));
                    }
                } else if let Some(path) = entry.as_str() {
                    entries_out.push((expand_user_home(path, home), 0));
                }
            }
        }
        return entries_out;
    }
    parse_jetbrains_xml(trimmed, home)
}

fn parse_jetbrains_xml(xml: &str, home: Option<&str>) -> Vec<(String, u64)> {
    let mut entries: Vec<(String, u64)> = Vec::new();
    let mut active_idx: Option<usize> = None;
    for raw_line in xml.lines() {
        let line = raw_line.trim();
        if line.starts_with("</entry>") {
            active_idx = None;
            continue;
        }
        if let Some(idx) = active_idx
            && line.starts_with("<option ")
            && (line.contains("activationTimestamp") || line.contains("projectOpenTimestamp"))
            && let Some(ts_str) = extract_xml_attr(line, "value=\"")
            && let Ok(ts) = ts_str.parse::<u64>()
        {
            entries[idx].1 = entries[idx].1.max(ts);
            continue;
        }
        if !line.starts_with("<entry ") && !line.starts_with("<option ") {
            continue;
        }
        for attr in ["key=\"", "value=\""] {
            let Some(raw_val) = extract_xml_attr(line, attr) else {
                continue;
            };
            let raw = unescape_xml(raw_val);
            if looks_like_project_path(&raw) {
                let expanded = expand_user_home(&raw, home);
                if let Some(pos) = entries.iter().position(|(p, _)| p == &expanded) {
                    if line.starts_with("<entry ") {
                        active_idx = Some(pos);
                    }
                } else {
                    entries.push((expanded, 0));
                    if line.starts_with("<entry ") {
                        active_idx = Some(entries.len() - 1);
                    }
                }
            }
        }
    }
    if entries.iter().any(|(_, ts)| *ts > 0) {
        entries.sort_by_key(|a| std::cmp::Reverse(a.1));
    }
    entries
}

fn extract_xml_attr<'a>(line: &'a str, attr_prefix: &str) -> Option<&'a str> {
    let start = line.find(attr_prefix)? + attr_prefix.len();
    let end = line[start..].find('"')?;
    Some(&line[start..start + end])
}

fn looks_like_project_path(raw: &str) -> bool {
    raw.starts_with("$USER_HOME$/")
        || raw.starts_with("$USER_HOME$\\")
        || raw.starts_with('/')
        || raw.starts_with('~')
        || is_windows_drive_path(raw)
}

fn is_windows_drive_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
}

fn expand_user_home(raw: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(str::trim).filter(|h| !h.is_empty()) else {
        return raw.to_owned();
    };
    if let Some(rest) = raw
        .strip_prefix("$USER_HOME$/")
        .or_else(|| raw.strip_prefix("$USER_HOME$\\"))
    {
        let sep = if home.contains('\\') && !home.contains('/') {
            '\\'
        } else {
            '/'
        };
        let home = home.trim_end_matches(['/', '\\']);
        if sep == '\\' {
            format!("{home}\\{}", rest.replace('/', "\\"))
        } else {
            format!("{home}/{rest}")
        }
    } else {
        raw.to_owned()
    }
}

fn unescape_xml(raw: &str) -> String {
    raw.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
pub fn projects_from_raw(
    editor: EditorKind,
    raw_paths: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Vec<Project> {
    let timed: Vec<(String, u64)> = raw_paths.iter().map(|p| (p.clone(), 0)).collect();
    projects_from_timed(editor, &timed, |path| exists(path).then_some(0))
}

pub fn projects_from_timed(
    editor: EditorKind,
    raw_entries: &[(String, u64)],
    stat_mtime: impl Fn(&Path) -> Option<u64>,
) -> Vec<Project> {
    let mut projects = Vec::new();
    for (raw, hint_ts) in raw_entries {
        let Some(resolved) = resolve(raw) else {
            continue;
        };
        let path = if resolved.extension().and_then(|ext| ext.to_str()) == Some("code-workspace") {
            resolved.parent().map(Path::to_path_buf).unwrap_or(resolved)
        } else {
            resolved
        };
        if let Some(fs_mtime) = stat_mtime(&path) {
            let recent_rank = projects.len();
            projects.push(Project {
                editor,
                path,
                mtime_ms: fs_mtime.max(*hint_ts),
                recent_rank,
            });
        }
    }
    projects
}

pub fn resolve(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(raw)
        && url.scheme() == "file"
    {
        let decoded = percent_decode(url.path());
        if decoded.is_empty() {
            return None;
        }
        let normalized = if let Some(stripped) = decoded.strip_prefix('/')
            && is_windows_drive_path(stripped)
        {
            stripped.to_owned()
        } else {
            decoded
        };
        return Some(PathBuf::from(normalized));
    }
    if raw.starts_with('/') || raw.starts_with('~') || raw.contains(':') {
        return Some(PathBuf::from(raw));
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;
    while idx < bytes.len() {
        if bytes[idx] == b'%'
            && idx + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[idx + 1]), hex_val(bytes[idx + 2]))
        {
            out.push((hi << 4) | lo);
            idx += 3;
            continue;
        }
        out.push(bytes[idx]);
        idx += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn dedup(projects: Vec<Project>) -> Vec<Project> {
    let mut index_by_path = std::collections::BTreeMap::<String, usize>::new();
    let mut unique: Vec<Project> = Vec::new();
    for project in projects {
        let key = project.path.display().to_string();
        if let Some(&idx) = index_by_path.get(&key) {
            let existing = &unique[idx];
            let better = project.mtime_ms > existing.mtime_ms
                || (project.mtime_ms == existing.mtime_ms
                    && project.recent_rank < existing.recent_rank);
            if better {
                unique[idx] = project;
            }
        } else {
            index_by_path.insert(key, unique.len());
            unique.push(project);
        }
    }
    unique
}
