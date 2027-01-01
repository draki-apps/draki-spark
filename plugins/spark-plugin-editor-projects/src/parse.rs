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
}

pub fn collect_storage_paths(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    walk(&value, &mut paths);
    paths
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
}

#[cfg(test)]
pub fn parse_jetbrains(text: &str) -> Vec<String> {
    parse_jetbrains_with_home(text, None)
}

pub fn parse_jetbrains_with_home(text: &str, home: Option<&str>) -> Vec<String> {
    let trimmed = text.trim_start();
    if trimmed.starts_with('{') {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
            return Vec::new();
        };
        let mut paths = Vec::new();
        if let Some(entries) = value.get("recentPaths").and_then(|entry| entry.as_array()) {
            for entry in entries {
                if let Ok(parsed) = serde_json::from_value::<JetEntry>(entry.clone()) {
                    if !parsed.path.is_empty() {
                        paths.push(expand_user_home(&parsed.path, home));
                    }
                } else if let Some(path) = entry.as_str() {
                    paths.push(expand_user_home(path, home));
                }
            }
        }
        return paths;
    }
    parse_jetbrains_xml(trimmed, home)
}

fn parse_jetbrains_xml(xml: &str, home: Option<&str>) -> Vec<String> {
    let mut paths = Vec::new();
    for line in xml.lines() {
        let line = line.trim();
        for attr in ["key=\"", "value=\""] {
            if !(line.starts_with("<entry ") || line.starts_with("<option ")) {
                continue;
            }
            let Some(start) = line.find(attr).map(|idx| idx + attr.len()) else {
                continue;
            };
            let Some(end) = line[start..].find('"') else {
                continue;
            };
            let raw = unescape_xml(&line[start..start + end]);
            if looks_like_project_path(&raw) {
                let expanded = expand_user_home(&raw, home);
                if !paths.contains(&expanded) {
                    paths.push(expanded);
                }
            }
        }
    }
    paths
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

pub fn projects_from_raw(
    editor: EditorKind,
    raw_paths: &[String],
    exists: impl Fn(&Path) -> bool,
) -> Vec<Project> {
    let mut projects = Vec::new();
    for raw in raw_paths {
        if let Some(path) = resolve(raw) {
            let path = if path.extension().and_then(|ext| ext.to_str()) == Some("code-workspace") {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            } else {
                path
            };
            if exists(&path) {
                projects.push(Project { editor, path });
            }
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
    let mut seen = std::collections::BTreeSet::new();
    let mut unique = Vec::new();
    for project in projects {
        if seen.insert(project.path.display().to_string()) {
            unique.push(project);
        }
    }
    unique
}
