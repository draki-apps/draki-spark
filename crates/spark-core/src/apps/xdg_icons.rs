use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::bplist::{MAX_PLIST_BYTES, read_capped_regular_file};
use super::xdg::desktop_entry_single_field;

const FLATPAK_SYSTEM_ICONS: &str = "/var/lib/flatpak/exports/share/icons";
const SNAP_SYSTEM_ICONS: &str = "/var/lib/snapd/desktop/icons";

const ICON_THEMES: &[&str] = &["hicolor", "Adwaita", "Yaru", "gnome"];
const ICON_SIZES: &[&str] = &[
    "256x256", "128x128", "512x512", "96x96", "64x64", "48x48", "scalable",
];
const ICON_CONTEXTS: &[&str] = &["apps", "categories", "preferences", "devices", "places"];
const ICON_EXTS: &[&str] = &["png", "svg", "xpm", "ico"];

/// Returns the `Icon=` value declared in a Freedesktop `.desktop` file.
pub fn desktop_icon_value(desktop_path: &Path) -> Option<String> {
    let bytes = read_capped_regular_file(desktop_path, MAX_PLIST_BYTES)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    desktop_entry_single_field(text, "Icon").map(ToOwned::to_owned)
}

/// Resolves the `Icon=` entry of a `.desktop` file against Freedesktop icon directories.
pub fn desktop_icon_path(desktop_path: &Path) -> Option<PathBuf> {
    let icon = desktop_icon_value(desktop_path)?;
    resolve_freedesktop_icon(&icon)
}

/// Ordered Freedesktop icon search roots covering XDG, Flatpak, Snap, and legacy pixmaps.
pub fn freedesktop_icon_roots(
    data_home: Option<OsString>,
    data_dirs: Option<OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push = |dir: PathBuf| {
        if !roots.contains(&dir) {
            roots.push(dir);
        }
    };
    if let Some(h) = &home {
        push(h.join(".icons"));
    }
    if let Some(dh) = data_home {
        push(PathBuf::from(dh).join("icons"));
    } else if let Some(h) = &home {
        push(h.join(".local/share/icons"));
    }
    if let Some(h) = &home {
        push(h.join(".local/share/flatpak/exports/share/icons"));
    }
    if let Some(dd) = data_dirs {
        for dir in std::env::split_paths(&dd) {
            push(dir.join("icons"));
        }
    } else {
        push(PathBuf::from("/usr/local/share/icons"));
        push(PathBuf::from("/usr/share/icons"));
    }
    push(PathBuf::from(FLATPAK_SYSTEM_ICONS));
    push(PathBuf::from(SNAP_SYSTEM_ICONS));
    push(PathBuf::from("/usr/share/pixmaps"));
    roots
}

/// Resolves a Freedesktop `Icon=` name or path using live XDG/Flatpak/Snap icon roots.
pub fn resolve_freedesktop_icon(icon: &str) -> Option<PathBuf> {
    let roots = freedesktop_icon_roots(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("XDG_DATA_DIRS"),
        dirs::home_dir(),
    );
    resolve_freedesktop_icon_in(icon, &roots)
}

/// Resolves a Freedesktop `Icon=` name or path within explicit `icon_roots`.
pub fn resolve_freedesktop_icon_in(icon: &str, icon_roots: &[PathBuf]) -> Option<PathBuf> {
    let icon = icon.trim();
    if icon.is_empty() || icon.chars().any(char::is_control) {
        return None;
    }
    let direct = Path::new(icon);
    if direct.is_absolute() {
        if direct
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return None;
        }
        return direct.is_file().then(|| direct.to_path_buf());
    }
    if icon == "." || icon.contains("..") || icon.contains('/') || icon.contains('\\') {
        return None;
    }
    let names = icon_filename_candidates(icon);
    for root in icon_roots {
        if !root.is_dir() {
            continue;
        }
        for theme in ICON_THEMES {
            let theme_dir = root.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for size in ICON_SIZES {
                for ctx in ICON_CONTEXTS {
                    for candidate in &names {
                        let p1 = theme_dir.join(size).join(ctx).join(candidate);
                        if p1.is_file() {
                            return Some(p1);
                        }
                        let p2 = theme_dir.join(ctx).join(size).join(candidate);
                        if p2.is_file() {
                            return Some(p2);
                        }
                    }
                }
            }
        }
        for candidate in &names {
            let pixmap = root.join(candidate);
            if pixmap.is_file() {
                return Some(pixmap);
            }
        }
    }
    None
}

fn icon_filename_candidates(icon: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(ICON_EXTS.len() + 1);
    if let Some(ext) = Path::new(icon).extension().and_then(|e| e.to_str())
        && ICON_EXTS.iter().any(|k| ext.eq_ignore_ascii_case(k))
    {
        out.push(icon.to_string());
        if let Some(stem) = Path::new(icon).file_stem().and_then(|s| s.to_str()) {
            for e in ICON_EXTS {
                let name = format!("{stem}.{e}");
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        return out;
    }
    for ext in ICON_EXTS {
        out.push(format!("{icon}.{ext}"));
    }
    out
}
