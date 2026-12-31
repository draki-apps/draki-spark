//! Cached PNG icons for macOS `.app` bundles.
//!
//! Extraction runs off the UI thread (search snapshots are built on the Tokio
//! runtime) and is memoized so later queries only hit the cache directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use spark_core::apps::bundle_icon_candidates;

const ICON_PX: &str = "128";

pub fn prefetch_action_icons() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            let _ = resolve_action_icon_path("finder");
            let _ = resolve_action_icon_path("vscode");
            let _ = resolve_action_icon_path("terminal");
        });
    });
}

pub fn resolve_action_icon_path(icon_key: &str) -> String {
    match icon_key {
        "finder" => cached_app_icon("/System/Library/CoreServices/Finder.app"),
        "vscode" => {
            let bundle = vscode_app_bundle();
            if bundle.is_empty() {
                String::new()
            } else {
                cached_app_icon(bundle)
            }
        }
        "terminal" => cached_app_icon("/System/Applications/Utilities/Terminal.app"),
        _ => String::new(),
    }
}

fn vscode_app_bundle() -> &'static str {
    static BUNDLE: OnceLock<String> = OnceLock::new();
    BUNDLE.get_or_init(locate_vscode_bundle).as_str()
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

pub fn cached_app_icon(path: &str) -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    let Some(bundle) = resolve_app_bundle(path) else {
        return String::new();
    };
    if !bundle.is_dir() {
        return String::new();
    }
    let key = bundle.to_string_lossy().into_owned();
    let mut cache = icon_cache().lock().expect("app icon cache mutex poisoned");
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    let rendered = render_cached_icon(&bundle).unwrap_or_default();
    cache.insert(key, rendered.clone());
    rendered
}

fn icon_cache() -> &'static Mutex<HashMap<String, String>> {
    static CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn resolve_app_bundle(path: &str) -> Option<PathBuf> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".app") {
        return Some(PathBuf::from(trimmed));
    }
    let marker = ".app/contents/macos/";
    let idx = lower.find(marker)?;
    Some(PathBuf::from(&trimmed[..idx + ".app".len()]))
}

fn render_cached_icon(bundle: &Path) -> Option<String> {
    let sources = icon_sources(bundle);
    let dest = cache_destination(bundle);
    if cache_is_fresh(&dest, bundle, &sources) {
        return Some(dest.to_string_lossy().into_owned());
    }
    let parent = dest.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    for source in &sources {
        if sips_to_png(source, &dest) {
            return Some(dest.to_string_lossy().into_owned());
        }
    }
    if workspace_icon_png(bundle, &dest) {
        return Some(dest.to_string_lossy().into_owned());
    }
    None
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
    let Ok(read) = std::fs::read_dir(&resources) else {
        return found;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if is_raster_icon(&path) {
            found.push(path);
            break;
        }
    }
    found
}

fn push_icon_variant(resources: &Path, name: &str, found: &mut Vec<PathBuf>) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let direct = resources.join(trimmed);
    found.push(direct);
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

fn cache_destination(bundle: &Path) -> PathBuf {
    cache_dir().join(format!("{}.png", cache_key(&bundle.to_string_lossy())))
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("app-icons")
}

fn cache_key(path: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn cache_is_fresh(dest: &Path, bundle: &Path, sources: &[PathBuf]) -> bool {
    let Some(dest_time) = modified(dest) else {
        return false;
    };
    let plist = bundle.join("Contents").join("Info.plist");
    if modified(&plist).is_some_and(|time| time > dest_time) {
        return false;
    }
    sources.iter().filter(|path| path.is_file()).all(|path| {
        modified(path)
            .map(|time| time <= dest_time)
            .unwrap_or(false)
    })
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

fn sips_to_png(source: &Path, dest: &Path) -> bool {
    if !source.is_file() {
        return false;
    }
    let tmp = dest.with_extension("part.png");
    let _ = std::fs::remove_file(&tmp);
    let ok = Command::new("sips")
        .args(["-s", "format", "png", "-z", ICON_PX, ICON_PX])
        .arg(source)
        .arg("--out")
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !ok || !tmp.is_file() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

fn workspace_icon_png(bundle: &Path, dest: &Path) -> bool {
    let full = dest.with_extension("full.png");
    let _ = std::fs::remove_file(&full);
    let script = r#"use framework "AppKit"
on run argv
  set bundlePath to item 1 of argv
  set outPath to item 2 of argv
  set ws to current application's NSWorkspace's sharedWorkspace()
  set image to ws's iconForFile:bundlePath
  set tiffData to image's TIFFRepresentation()
  set bitmap to current application's NSBitmapImageRep's imageRepWithData:tiffData
  set pngData to bitmap's representationUsingType:4 |properties|:(missing value)
  return pngData's writeToFile:outPath atomically:true
end run"#;
    let ok = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .arg("--")
        .arg(bundle)
        .arg(&full)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !ok || !full.is_file() {
        let _ = std::fs::remove_file(&full);
        return false;
    }
    let resized = sips_to_png(&full, dest);
    let _ = std::fs::remove_file(&full);
    resized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    const TINY_PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn resolves_app_bundle_from_executable_path() {
        let bundle =
            resolve_app_bundle("/Applications/FastNet.app/Contents/MacOS/fastnet").expect("bundle");
        assert_eq!(bundle, PathBuf::from("/Applications/FastNet.app"));
        assert!(resolve_app_bundle("/tmp/notes.txt").is_none());
        assert_eq!(
            resolve_app_bundle("/Applications/FastNet.app").unwrap(),
            PathBuf::from("/Applications/FastNet.app")
        );
    }

    #[test]
    fn non_app_paths_do_not_render_icons() {
        assert!(cached_app_icon("").is_empty());
        assert!(cached_app_icon("/tmp/notes.txt").is_empty());
    }

    #[test]
    fn unknown_action_icons_leave_the_phosphor_fallback() {
        assert!(resolve_action_icon_path("copy").is_empty());
        assert!(resolve_action_icon_path("copy-absolute").is_empty());
        assert!(resolve_action_icon_path("filename").is_empty());
        assert!(resolve_action_icon_path("folder").is_empty());
        assert!(resolve_action_icon_path("").is_empty());
    }

    #[test]
    fn known_action_icons_resolve_without_panicking() {
        let _ = resolve_action_icon_path("finder");
        let _ = resolve_action_icon_path("vscode");
        let _ = resolve_action_icon_path("terminal");
        prefetch_action_icons();
        prefetch_action_icons();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn caches_png_from_bundle_icon_file() {
        let root = std::env::temp_dir().join(format!(
            "draki-spark-icon-test-{}-{}",
            std::process::id(),
            cache_key("demo")
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let bundle = root.join("Demo.app");
        let resources = bundle.join("Contents").join("Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(
            bundle.join("Contents").join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist><dict>
<key>CFBundleDisplayName</key><string>Demo</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
</dict></plist>"#,
        )
        .unwrap();
        std::fs::write(resources.join("AppIcon.png"), TINY_PNG).unwrap();

        let first = cached_app_icon(&bundle.to_string_lossy());
        assert!(first.ends_with(".png"), "{first}");
        assert!(Path::new(&first).is_file());
        let bytes = std::fs::read(&first).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"));
        let second = cached_app_icon(&bundle.to_string_lossy());
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn extracts_installed_fastnet_icon_when_present() {
        let bundle = Path::new("/Applications/fastnet.app");
        if !bundle.is_dir() {
            return;
        }
        let icon = cached_app_icon(&bundle.to_string_lossy());
        assert!(Path::new(&icon).is_file(), "{icon}");
        let bytes = std::fs::read(&icon).unwrap();
        assert!(bytes.starts_with(b"\x89PNG"));
    }
}
