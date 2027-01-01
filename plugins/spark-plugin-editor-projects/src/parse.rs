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

pub fn parse_jetbrains(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    if let Some(entries) = value.get("recentPaths").and_then(|entry| entry.as_array()) {
        for entry in entries {
            if let Ok(parsed) = serde_json::from_value::<JetEntry>(entry.clone()) {
                if !parsed.path.is_empty() {
                    paths.push(parsed.path);
                }
            } else if let Some(path) = entry.as_str() {
                paths.push(path.to_owned());
            }
        }
    }
    paths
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

fn resolve(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(raw)
        && url.scheme() == "file"
    {
        return url.to_file_path().ok();
    }
    if raw.starts_with('/') || raw.starts_with('~') || raw.contains(':') {
        return Some(PathBuf::from(raw));
    }
    None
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
