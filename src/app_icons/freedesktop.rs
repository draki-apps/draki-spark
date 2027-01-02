//! Pure-Rust Freedesktop Icon Theme & `.desktop` `Icon=` search precedence.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};

const PREFERRED_SIZES: &[(&str, &str)] = &[
    ("64x64", "64"),
    ("128x128", "128"),
    ("48x48", "48"),
    ("scalable", "scalable"),
];
const FALLBACK_SIZES: &[(&str, &str)] = &[
    ("256x256", "256"),
    ("512x512", "512"),
    ("96x96", "96"),
    ("32x32", "32"),
    ("24x24", "24"),
    ("16x16", "16"),
];
const ICON_CONTEXTS: &[&str] = &[
    "apps",
    "places",
    "categories",
    "devices",
    "mimetypes",
    "status",
    "actions",
];
const ICON_EXTS: &[&str] = &["png", "svg"];
const MAX_THEME_CHAIN: usize = 8;

#[derive(Debug, Clone, Default)]
pub(super) struct IconSearchDirs {
    pub(super) theme_roots: Vec<PathBuf>,
    pub(super) pixmap_roots: Vec<PathBuf>,
}

pub(super) fn parse_gsettings_theme(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('@') {
        return None;
    }
    let unquoted = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .or_else(|| trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
        .unwrap_or(trimmed)
        .trim();
    is_safe_token(unquoted).then(|| unquoted.to_string())
}

pub(super) fn parse_desktop_icon(text: &str) -> Option<String> {
    let (mut in_entry, mut saw_section) = (false, false);
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() >= 2 {
            saw_section = true;
            in_entry = &line[1..line.len() - 1] == "Desktop Entry";
            continue;
        }
        if saw_section && !in_entry {
            continue;
        }
        if let Some((key, value)) = line.split_once('=')
            && key.trim() == "Icon"
        {
            let clean = value.trim().trim_matches(['"', '\'']).trim().to_string();
            return (!clean.is_empty()).then_some(clean);
        }
    }
    None
}

pub(super) fn default_icon_search_dirs(
    home: Option<&Path>,
    xdg_data_home: Option<&Path>,
) -> IconSearchDirs {
    let mut theme_roots = Vec::new();
    if let Some(xdg) = xdg_data_home {
        push_unique(&mut theme_roots, xdg.join("icons"));
    }
    if let Some(home) = home {
        push_unique(&mut theme_roots, home.join(".local/share/icons"));
        push_unique(
            &mut theme_roots,
            home.join(".local/share/flatpak/exports/share/icons"),
        );
    }
    push_unique(&mut theme_roots, PathBuf::from("/usr/share/icons"));
    push_unique(
        &mut theme_roots,
        PathBuf::from("/var/lib/flatpak/exports/share/icons"),
    );

    let mut pixmap_roots = vec![PathBuf::from("/usr/share/pixmaps")];
    for root in &theme_roots {
        push_unique(&mut pixmap_roots, root.clone());
    }
    IconSearchDirs {
        theme_roots,
        pixmap_roots,
    }
}

pub(super) fn build_theme_chain(active_theme: &str, theme_roots: &[PathBuf]) -> Vec<String> {
    let mut chain = Vec::new();
    let mut queue: Vec<String> = parse_gsettings_theme(active_theme).into_iter().collect();
    let mut idx = 0;
    while idx < queue.len() && chain.len() < MAX_THEME_CHAIN {
        let theme = queue[idx].clone();
        idx += 1;
        if chain.contains(&theme) {
            continue;
        }
        for parent in read_theme_inherits(&theme, theme_roots) {
            if !chain.contains(&parent) && !queue.contains(&parent) {
                queue.push(parent);
            }
        }
        chain.push(theme);
    }
    for fallback in ["Adwaita", "hicolor"] {
        if !chain.iter().any(|existing| existing == fallback) {
            chain.push(fallback.to_string());
        }
    }
    chain
}

const MAX_THEME_INDEX_BYTES: u64 = 256 * 1024;

fn read_theme_inherits(theme: &str, theme_roots: &[PathBuf]) -> Vec<String> {
    for root in theme_roots {
        let index_path = root.join(theme).join("index.theme");
        if !super::is_regular_file_bounded(&index_path, MAX_THEME_INDEX_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(index_path) else {
            continue;
        };
        for line in text.lines().map(str::trim).filter(|l| !l.starts_with('#')) {
            if let Some((k, v)) = line.split_once('=')
                && k.trim().eq_ignore_ascii_case("Inherits")
            {
                return v
                    .split([',', ';'])
                    .filter_map(parse_gsettings_theme)
                    .collect();
            }
        }
    }
    Vec::new()
}

pub(super) fn resolve_freedesktop_icon(
    icon_spec: &str,
    active_theme: &str,
    dirs: &IconSearchDirs,
) -> Option<PathBuf> {
    let trimmed = icon_spec.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    if trimmed.contains('/') {
        return resolve_explicit_icon_path(Path::new(trimmed));
    }
    let stem = strip_icon_ext(trimmed);
    if !is_safe_token(stem) {
        return None;
    }
    for theme in build_theme_chain(active_theme, &dirs.theme_roots) {
        for root in &dirs.theme_roots {
            let dir = root.join(&theme);
            if dir.is_dir()
                && let Some(hit) = find_in_theme(&dir, stem, PREFERRED_SIZES)
                    .or_else(|| find_in_theme(&dir, stem, FALLBACK_SIZES))
            {
                return Some(hit);
            }
        }
    }
    find_in_pixmaps(&dirs.pixmap_roots, stem, trimmed)
}

fn resolve_explicit_icon_path(candidate: &Path) -> Option<PathBuf> {
    if !candidate.is_absolute() {
        return None;
    }
    if is_icon_file(candidate) {
        return Some(candidate.to_path_buf());
    }
    candidate.extension().is_none().then_some(())?;
    ICON_EXTS
        .iter()
        .map(|ext| candidate.with_extension(ext))
        .find(|p| p.is_file())
}

fn find_in_theme(theme_dir: &Path, stem: &str, sizes: &[(&str, &str)]) -> Option<PathBuf> {
    for (dir_size, short_size) in sizes {
        for context in ICON_CONTEXTS {
            for ext in ICON_EXTS {
                let file = format!("{stem}.{ext}");
                for candidate in [
                    theme_dir.join(dir_size).join(context).join(&file),
                    theme_dir.join(context).join(short_size).join(&file),
                ] {
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

fn find_in_pixmaps(pixmap_roots: &[PathBuf], stem: &str, original: &str) -> Option<PathBuf> {
    for root in pixmap_roots {
        for ext in ICON_EXTS {
            let candidate = root.join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let exact = root.join(original);
        if is_icon_file(&exact) {
            return Some(exact);
        }
    }
    None
}

fn strip_icon_ext(name: &str) -> &str {
    for ext in [".png", ".svg", ".xpm"] {
        if let Some(split) = name.len().checked_sub(ext.len()).filter(|&idx| idx > 0)
            && name
                .get(split..)
                .is_some_and(|tail| tail.eq_ignore_ascii_case(ext))
        {
            return &name[..split];
        }
    }
    name
}

pub(super) fn is_safe_token(token: &str) -> bool {
    !token.is_empty()
        && token != "."
        && !token.contains("..")
        && !token.contains(['/', '\\'])
        && !token.chars().any(char::is_control)
}

pub(super) fn is_icon_file(path: &Path) -> bool {
    (has_ext(path, "png") || has_ext(path, "svg")) && path.is_file()
}

pub(super) fn has_ext(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected))
}

pub(super) fn push_unique(list: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !list.contains(&candidate) {
        list.push(candidate);
    }
}
