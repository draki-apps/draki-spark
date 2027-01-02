//! Linux (GNOME) `.desktop` icon caching, `gsettings` theme lookup, and `rsvg-convert` rasterization.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use super::freedesktop::{
    IconSearchDirs, default_icon_search_dirs, has_ext, is_icon_file, parse_desktop_icon,
    parse_gsettings_theme, push_unique, resolve_freedesktop_icon,
};
use super::{
    MAX_ICON_FILE_BYTES, SUBPROCESS_TIMEOUT, atomic_copy_file, cache_destination, is_png_file,
    is_regular_file_bounded, is_symlink, modified, run_stdout_with_timeout, run_with_timeout,
    unique_temp_path,
};

const ICON_PX: &str = "64";
const MAX_DESKTOP_FILE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LinuxIconTarget {
    DesktopFile(PathBuf),
    DirectIcon(PathBuf),
    ThemeName(String),
}

impl LinuxIconTarget {
    pub(super) fn cache_lookup_key(&self) -> String {
        let theme = active_gnome_theme();
        match self {
            Self::DesktopFile(path) => format!("linux:{theme}:desktop:{}", path.to_string_lossy()),
            Self::DirectIcon(path) => format!("linux:direct:{}", path.to_string_lossy()),
            Self::ThemeName(name) => format!("linux:{theme}:icon:{name}"),
        }
    }
}

pub(super) fn action_icon(icon_key: &str) -> String {
    let (desktop_names, fallback_icons): (&[&str], &[&str]) = match icon_key {
        "finder" => (
            &["org.gnome.Nautilus.desktop", "nautilus.desktop"],
            &["org.gnome.Nautilus", "system-file-manager"],
        ),
        "vscode" => (
            &[
                "code.desktop",
                "com.visualstudio.code.desktop",
                "codium.desktop",
            ],
            &["vscode", "com.visualstudio.code", "code"],
        ),
        "terminal" => (
            &[
                "org.gnome.Console.desktop",
                "org.gnome.Ptyxis.desktop",
                "org.gnome.Terminal.desktop",
            ],
            &[
                "org.gnome.Console",
                "org.gnome.Terminal",
                "utilities-terminal",
            ],
        ),
        _ => return String::new(),
    };
    for app_dir in xdg_application_dirs(dirs::home_dir().as_deref()) {
        for name in desktop_names {
            let candidate = app_dir.join(name);
            if candidate.is_file() {
                let resolved = super::cached_app_icon(&candidate.to_string_lossy());
                if !resolved.is_empty() {
                    return resolved;
                }
            }
        }
    }
    fallback_icons
        .iter()
        .find_map(|name| render_cached_icon(&LinuxIconTarget::ThemeName((*name).to_string())))
        .unwrap_or_default()
}

fn xdg_application_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        push_unique(&mut out, PathBuf::from(xdg).join("applications"));
    }
    if let Some(home) = home {
        push_unique(&mut out, home.join(".local/share/applications"));
        push_unique(
            &mut out,
            home.join(".local/share/flatpak/exports/share/applications"),
        );
    }
    for sys in [
        "/usr/local/share/applications",
        "/usr/share/applications",
        "/var/lib/flatpak/exports/share/applications",
    ] {
        push_unique(&mut out, PathBuf::from(sys));
    }
    out
}

pub(super) fn resolve_target(path: &str) -> Option<LinuxIconTarget> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = Path::new(trimmed);
    if has_ext(candidate, "desktop") && candidate.is_file() {
        return Some(LinuxIconTarget::DesktopFile(candidate.to_path_buf()));
    }
    is_icon_file(candidate).then(|| LinuxIconTarget::DirectIcon(candidate.to_path_buf()))
}

pub(super) fn render_cached_icon(target: &LinuxIconTarget) -> Option<String> {
    let xdg = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let dirs = default_icon_search_dirs(dirs::home_dir().as_deref(), xdg.as_deref());
    let dest = cache_destination(&target.cache_lookup_key());
    render_with_search_dirs(target, active_gnome_theme(), &dirs, &dest, rsvg_to_png)
}

pub(super) fn render_with_search_dirs<F>(
    target: &LinuxIconTarget,
    active_theme: &str,
    dirs: &IconSearchDirs,
    dest: &Path,
    rasterize_svg: F,
) -> Option<String>
where
    F: Fn(&Path, &Path) -> bool,
{
    let (source, desktop) = match target {
        LinuxIconTarget::DesktopFile(desktop_path) => {
            if !is_regular_file_bounded(desktop_path, MAX_DESKTOP_FILE_BYTES) {
                return None;
            }
            let icon = parse_desktop_icon(&std::fs::read_to_string(desktop_path).ok()?)?;
            (
                resolve_freedesktop_icon(&icon, active_theme, dirs)?,
                Some(desktop_path.as_path()),
            )
        }
        LinuxIconTarget::DirectIcon(path) => (is_icon_file(path).then(|| path.clone())?, None),
        LinuxIconTarget::ThemeName(name) => {
            (resolve_freedesktop_icon(name, active_theme, dirs)?, None)
        }
    };
    if is_symlink(dest) {
        return None;
    }
    if linux_cache_is_fresh(dest, &source, desktop) {
        return Some(dest.to_string_lossy().into_owned());
    }
    if has_ext(&source, "png") {
        let out = if atomic_copy_file(&source, dest, "part") {
            dest
        } else {
            &source
        };
        return Some(out.to_string_lossy().into_owned());
    }
    if has_ext(&source, "svg") {
        let out = if rasterize_svg(&source, dest) {
            dest
        } else {
            &source
        };
        return Some(out.to_string_lossy().into_owned());
    }
    None
}

fn linux_cache_is_fresh(dest: &Path, source: &Path, desktop_path: Option<&Path>) -> bool {
    let Some(dest_time) = modified(dest).filter(|_| is_png_file(dest)) else {
        return false;
    };
    if desktop_path
        .and_then(modified)
        .is_some_and(|t| t > dest_time)
    {
        return false;
    }
    modified(source).is_some_and(|t| t <= dest_time)
}

pub(super) fn rsvg_convert_args(tmp: &Path, source: &Path) -> Vec<std::ffi::OsString> {
    vec![
        "-w".into(),
        ICON_PX.into(),
        "-h".into(),
        ICON_PX.into(),
        "-f".into(),
        "png".into(),
        "-o".into(),
        tmp.as_os_str().to_os_string(),
        "--".into(),
        source.as_os_str().to_os_string(),
    ]
}

pub(super) fn rsvg_to_png(source: &Path, dest: &Path) -> bool {
    if is_symlink(dest) || !is_regular_file_bounded(source, MAX_ICON_FILE_BYTES) {
        return false;
    }
    let Some(parent) = dest.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let tmp = unique_temp_path(dest, "svg");
    let mut cmd = Command::new("rsvg-convert");
    cmd.args(rsvg_convert_args(&tmp, source));
    let ok = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
        && is_png_file(&tmp)
        && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

pub(super) fn active_gnome_theme() -> &'static str {
    static THEME: OnceLock<String> = OnceLock::new();
    THEME
        .get_or_init(|| {
            let mut cmd = Command::new("gsettings");
            cmd.args(["get", "org.gnome.desktop.interface", "icon-theme"]);
            run_stdout_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
                .and_then(|out| parse_gsettings_theme(&out))
                .unwrap_or_else(|| "Adwaita".to_string())
        })
        .as_str()
}
