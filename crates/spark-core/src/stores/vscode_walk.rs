//! Discover VS Code, Cursor, Windsurf, and Neovim snippet directories.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::vscode_import::SnippetImportSource;
use super::vscode_parse::parse_vscode_snippets_detailed;

pub(super) const IMPORT_WALK_DEPTH: usize = 3;
pub(super) const DISCOVERY_WALK_DEPTH: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostOs {
    Macos,
    Linux,
    Windows,
}

fn host_os() -> HostOs {
    if cfg!(target_os = "macos") {
        HostOs::Macos
    } else if cfg!(target_os = "windows") {
        HostOs::Windows
    } else {
        HostOs::Linux
    }
}

pub(super) struct SnippetRoot {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) path: PathBuf,
}

struct RootEnv<'a> {
    os: HostOs,
    home: Option<&'a Path>,
    xdg_config_home: Option<&'a str>,
    local_app_data: Option<&'a Path>,
    roaming_app_data: Option<&'a Path>,
}

pub(super) struct SnippetWalk {
    pub(super) files: Vec<PathBuf>,
    pub(super) skipped: usize,
}

pub(super) struct ScannedSnippets {
    pub(super) entries: Vec<super::snippets::SnippetEntry>,
    pub(super) skipped: usize,
}

pub(super) fn scan_vscode_source(source: &Path) -> anyhow::Result<ScannedSnippets> {
    if !source.exists() {
        anyhow::bail!("snippet source `{}` was not found", source.display());
    }
    if source.is_dir() {
        return Ok(parse_snippet_files(&walk_snippet_files(
            source,
            IMPORT_WALK_DEPTH,
        )));
    }
    if !source.is_file() {
        anyhow::bail!(
            "snippet source `{}` is not a snippet file or directory",
            source.display()
        );
    }
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    if !is_snippet_filename(name) {
        anyhow::bail!(
            "snippet source `{}` is not a .json or .code-snippets file",
            source.display()
        );
    }
    if is_package_json_name(name) {
        return Ok(ScannedSnippets {
            entries: Vec::new(),
            skipped: 1,
        });
    }
    Ok(parse_snippet_files(&SnippetWalk {
        files: vec![source.to_path_buf()],
        skipped: 0,
    }))
}

fn parse_snippet_files(walk: &SnippetWalk) -> ScannedSnippets {
    let mut scanned = ScannedSnippets {
        entries: Vec::new(),
        skipped: walk.skipped,
    };
    for file in &walk.files {
        absorb_snippet_file(file, &mut scanned);
    }
    scanned
}

fn absorb_snippet_file(path: &Path, scanned: &mut ScannedSnippets) {
    let Ok(bytes) = super::io::read_bounded_bytes(path, super::io::MAX_IMPORT_SNIPPET_BYTES) else {
        scanned.skipped += 1;
        return;
    };
    let Ok(text) = String::from_utf8(bytes) else {
        scanned.skipped += 1;
        return;
    };
    let stem = raw_file_stem(path);
    let Ok((snippets, skipped_entries)) = parse_vscode_snippets_detailed(&text, &stem) else {
        scanned.skipped += 1;
        return;
    };
    if snippets.is_empty() {
        scanned.skipped += 1;
        return;
    }
    scanned.skipped += skipped_entries;
    scanned.entries.extend(snippets);
}

pub(super) fn walk_snippet_files(root: &Path, max_depth: usize) -> SnippetWalk {
    let mut walk = SnippetWalk {
        files: Vec::new(),
        skipped: 0,
    };
    collect_snippet_files(root, 0, max_depth, &mut walk);
    walk.files.sort();
    walk
}

fn collect_snippet_files(dir: &Path, depth: usize, max_depth: usize, walk: &mut SnippetWalk) {
    let Ok(read) = std::fs::read_dir(dir) else {
        walk.skipped += 1;
        return;
    };
    let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            walk.skipped += 1;
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            walk.skipped += 1;
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let path = entry.path();
        if file_type.is_dir() {
            if depth < max_depth {
                collect_snippet_files(&path, depth + 1, max_depth, walk);
            }
            continue;
        }
        if !file_type.is_file() || !is_snippet_filename(&name) {
            continue;
        }
        if is_package_json_name(&name) {
            walk.skipped += 1;
            continue;
        }
        walk.files.push(path);
    }
}

fn count_snippet_files(root: &Path, max_depth: usize) -> usize {
    walk_snippet_files(root, max_depth).files.len()
}

fn is_snippet_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".json") || lower.ends_with(".code-snippets")
}

fn is_package_json_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("package.json")
}

fn raw_file_stem(path: &Path) -> String {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return String::new();
    };
    let lower = name.to_ascii_lowercase();
    if let Some(stem) = lower.strip_suffix(".code-snippets") {
        stem.to_owned()
    } else if let Some(stem) = lower.strip_suffix(".json") {
        stem.to_owned()
    } else {
        lower
    }
}

fn platform_snippet_roots(env: &RootEnv<'_>) -> Vec<SnippetRoot> {
    let mut roots = Vec::new();
    match env.os {
        HostOs::Windows => {
            if let Some(local) = env.local_app_data {
                roots.push(snippet_root(
                    "nvim",
                    "Neovim",
                    local.join("nvim").join("snippets"),
                ));
            }
            if let Some(roaming) = env.roaming_app_data {
                roots.push(snippet_root(
                    "vscode",
                    "VS Code",
                    roaming.join("Code").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "cursor",
                    "Cursor",
                    roaming.join("Cursor").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "windsurf",
                    "Windsurf",
                    roaming.join("Windsurf").join("User").join("snippets"),
                ));
            }
        }
        HostOs::Macos => {
            if let Some(home) = env.home {
                roots.push(snippet_root(
                    "nvim",
                    "Neovim",
                    home.join(".config").join("nvim").join("snippets"),
                ));
                let support = home.join("Library").join("Application Support");
                roots.push(snippet_root(
                    "vscode",
                    "VS Code",
                    support.join("Code").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "cursor",
                    "Cursor",
                    support.join("Cursor").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "windsurf",
                    "Windsurf",
                    support.join("Windsurf").join("User").join("snippets"),
                ));
            }
        }
        HostOs::Linux => {
            if let Some(home) = env.home {
                let config = home.join(".config");
                roots.push(snippet_root(
                    "nvim",
                    "Neovim",
                    config.join("nvim").join("snippets"),
                ));
                roots.push(snippet_root(
                    "vscode",
                    "VS Code",
                    config.join("Code").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "cursor",
                    "Cursor",
                    config.join("Cursor").join("User").join("snippets"),
                ));
                roots.push(snippet_root(
                    "windsurf",
                    "Windsurf",
                    config.join("Windsurf").join("User").join("snippets"),
                ));
            }
        }
    }
    if let Some(xdg) = env
        .xdg_config_home
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        roots.push(snippet_root(
            "nvim-xdg",
            "Neovim (XDG)",
            PathBuf::from(xdg).join("nvim").join("snippets"),
        ));
    }
    roots
}

pub(super) fn snippet_root(id: &str, label: &str, path: PathBuf) -> SnippetRoot {
    SnippetRoot {
        id: id.to_owned(),
        label: label.to_owned(),
        path,
    }
}

pub(super) fn discover_from_roots(roots: Vec<SnippetRoot>) -> Vec<SnippetImportSource> {
    let mut sources = Vec::new();
    let mut seen = HashSet::new();
    for root in roots {
        if !root.path.is_dir() {
            continue;
        }
        let key = std::fs::canonicalize(&root.path).unwrap_or_else(|_| root.path.clone());
        if !seen.insert(key) {
            continue;
        }
        let file_count = count_snippet_files(&root.path, DISCOVERY_WALK_DEPTH);
        if file_count == 0 {
            continue;
        }
        sources.push(SnippetImportSource {
            id: root.id,
            label: root.label,
            path: root.path,
            file_count,
        });
    }
    sources
}

/// Finds snippet directories for Neovim, VS Code, Cursor, and Windsurf.
pub fn discover_vscode_snippet_sources() -> Vec<SnippetImportSource> {
    let home = dirs::home_dir();
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let local = dirs::data_local_dir();
    let roaming = dirs::config_dir();
    let roots = platform_snippet_roots(&RootEnv {
        os: host_os(),
        home: home.as_deref(),
        xdg_config_home: xdg.as_deref(),
        local_app_data: local.as_deref(),
        roaming_app_data: roaming.as_deref(),
    });
    discover_from_roots(roots)
}

#[cfg(test)]
#[path = "tests_vscode_walk.rs"]
mod tests;
