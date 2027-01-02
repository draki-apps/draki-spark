//! macOS `.app` bundle icon resolution via `Info.plist`, `sips`, and `NSWorkspace`.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;

use spark_core::apps::bundle_icon_candidates;

use super::{
    MAX_ICON_FILE_BYTES, SUBPROCESS_TIMEOUT, cache_destination, is_png_file,
    is_regular_file_bounded, is_symlink, modified, run_with_timeout, unique_temp_path,
};

const ICON_PX: &str = "128";

pub(super) fn action_icon(icon_key: &str) -> String {
    match icon_key {
        "finder" => super::cached_app_icon("/System/Library/CoreServices/Finder.app"),
        "vscode" => {
            let bundle = locate_vscode_bundle();
            if bundle.is_empty() {
                String::new()
            } else {
                super::cached_app_icon(&bundle)
            }
        }
        "terminal" => super::cached_app_icon("/System/Applications/Utilities/Terminal.app"),
        _ => String::new(),
    }
}

fn locate_vscode_bundle() -> String {
    let mut candidates = vec![PathBuf::from("/Applications/Visual Studio Code.app")];
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join("Applications/Visual Studio Code.app"));
    }
    candidates
        .into_iter()
        .find(|path| path.is_dir())
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn resolve_target(path: &str) -> Option<PathBuf> {
    resolve_app_bundle(path).filter(|dir| dir.is_dir())
}

pub(super) fn resolve_app_bundle(path: &str) -> Option<PathBuf> {
    const INNER_MARKER: &[u8] = b".app/contents/macos/";
    let trimmed = path.trim();
    if trimmed.len() < 4 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    if bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".app") {
        return Some(PathBuf::from(trimmed));
    }
    let idx = bytes
        .windows(INNER_MARKER.len())
        .position(|window| window.eq_ignore_ascii_case(INNER_MARKER))?;
    Some(PathBuf::from(&trimmed[..idx + ".app".len()]))
}

pub(super) fn render_cached_icon(bundle: &Path) -> Option<String> {
    let sources = icon_sources(bundle);
    let dest = cache_destination(&bundle.to_string_lossy());
    if is_symlink(&dest) {
        return None;
    }
    if cache_is_fresh(&dest, bundle, &sources) {
        return Some(dest.to_string_lossy().into_owned());
    }
    std::fs::create_dir_all(dest.parent()?).ok()?;
    for source in &sources {
        if sips_to_png(source, &dest) {
            return Some(dest.to_string_lossy().into_owned());
        }
    }
    workspace_icon_png(bundle, &dest).then(|| dest.to_string_lossy().into_owned())
}

fn icon_sources(bundle: &Path) -> Vec<PathBuf> {
    let resources = bundle.join("Contents").join("Resources");
    let mut found = Vec::new();
    for name in bundle_icon_candidates(bundle) {
        push_icon_variant(&resources, &name, &mut found);
    }
    if found.iter().any(|path| path.is_file()) {
        return found;
    }
    if let Ok(read) = std::fs::read_dir(&resources)
        && let Some(path) = read.flatten().map(|e| e.path()).find(|p| is_raster_icon(p))
    {
        found.push(path);
    }
    found
}

fn push_icon_variant(resources: &Path, name: &str, found: &mut Vec<PathBuf>) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    found.push(resources.join(trimmed));
    if Path::new(trimmed).extension().is_none() {
        found.push(resources.join(format!("{trimmed}.icns")));
        found.push(resources.join(format!("{trimmed}.png")));
    }
}

fn is_raster_icon(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "icns" | "png" | "jpg" | "jpeg" | "tif" | "tiff" | "ico"
            )
        })
}

fn cache_is_fresh(dest: &Path, bundle: &Path, sources: &[PathBuf]) -> bool {
    let Some(dest_time) = modified(dest).filter(|_| is_png_file(dest)) else {
        return false;
    };
    let plist = bundle.join("Contents").join("Info.plist");
    if modified(&plist).is_some_and(|time| time > dest_time) {
        return false;
    }
    sources
        .iter()
        .filter(|path| path.is_file())
        .all(|path| modified(path).is_some_and(|time| time <= dest_time))
}

fn sips_to_png(source: &Path, dest: &Path) -> bool {
    if is_symlink(dest) || !is_regular_file_bounded(source, MAX_ICON_FILE_BYTES) {
        return false;
    }
    let tmp = unique_temp_path(dest, "part");
    let mut cmd = Command::new("sips");
    cmd.args(["-s", "format", "png", "-z", ICON_PX, ICON_PX])
        .arg(source)
        .arg("--out")
        .arg(&tmp);
    let ok = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
        && is_png_file(&tmp)
        && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

fn workspace_icon_png(bundle: &Path, dest: &Path) -> bool {
    if is_symlink(dest) {
        return false;
    }
    let full = unique_temp_path(dest, "full");
    let script = r#"use framework "AppKit"
on run argv
  set ws to current application's NSWorkspace's sharedWorkspace()
  set tiffData to (ws's iconForFile:(item 1 of argv))'s TIFFRepresentation()
  set bmp to current application's NSBitmapImageRep's imageRepWithData:tiffData
  set pngData to bmp's representationUsingType:4 |properties|:(missing value)
  return pngData's writeToFile:(item 2 of argv) atomically:true
end run"#;
    let mut cmd = Command::new("osascript");
    cmd.arg("-e").arg(script).arg("--").arg(bundle).arg(&full);
    let ok = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
        && is_regular_file_bounded(&full, MAX_ICON_FILE_BYTES);
    let resized = ok && sips_to_png(&full, dest);
    let _ = std::fs::remove_file(&full);
    resized
}
