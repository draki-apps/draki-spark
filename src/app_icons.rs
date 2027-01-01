//! Cached PNG icons for macOS `.app` bundles.
//!
//! Extraction runs off the UI thread (search snapshots are built on the Tokio
//! runtime) and is memoized so later queries only hit the cache directory.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use spark_core::apps::bundle_icon_candidates;

const ICON_PX: &str = "128";
const SUBPROCESS_TIMEOUT: Duration = Duration::from_secs(2);
const SUBPROCESS_POLL_START: Duration = Duration::from_millis(2);
const SUBPROCESS_POLL_MAX: Duration = Duration::from_millis(20);
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn prefetch_action_icons() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            for key in ["finder", "vscode", "terminal"] {
                let _ = resolve_action_icon_path(key);
            }
        });
    });
}

pub fn resolve_action_icon_path(icon_key: &str) -> String {
    static FINDER: OnceLock<String> = OnceLock::new();
    static VSCODE: OnceLock<String> = OnceLock::new();
    static TERMINAL: OnceLock<String> = OnceLock::new();
    match icon_key {
        "finder" => FINDER
            .get_or_init(|| cached_app_icon("/System/Library/CoreServices/Finder.app"))
            .clone(),
        "vscode" => VSCODE
            .get_or_init(|| {
                let bundle = locate_vscode_bundle();
                if bundle.is_empty() {
                    String::new()
                } else {
                    cached_app_icon(&bundle)
                }
            })
            .clone(),
        "terminal" => TERMINAL
            .get_or_init(|| cached_app_icon("/System/Applications/Utilities/Terminal.app"))
            .clone(),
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

pub fn cached_app_icon(path: &str) -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    let Some(bundle) = resolve_app_bundle(path).filter(|dir| dir.is_dir()) else {
        return String::new();
    };
    let key = bundle.to_string_lossy().into_owned();
    if let Some(hit) = icon_cache()
        .lock()
        .expect("app icon cache mutex poisoned")
        .get(&key)
        .cloned()
    {
        return hit;
    }
    // Render outside the global mutex so concurrent lookups never serialize behind `sips`/`osascript`.
    let rendered = render_cached_icon(&bundle).unwrap_or_default();
    let mut cache = icon_cache().lock().expect("app icon cache mutex poisoned");
    if let Some(existing) = cache.get(&key)
        && !existing.is_empty()
    {
        return existing.clone();
    }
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
    let idx = lower.find(".app/contents/macos/")?;
    Some(PathBuf::from(&trimmed[..idx + ".app".len()]))
}

fn render_cached_icon(bundle: &Path) -> Option<String> {
    let sources = icon_sources(bundle);
    let dest = cache_destination(bundle);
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

fn cache_destination(bundle: &Path) -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("app-icons")
        .join(format!("{}.png", cache_key(&bundle.to_string_lossy())))
}

fn cache_key(path: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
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
    sources
        .iter()
        .filter(|path| path.is_file())
        .all(|path| modified(path).is_some_and(|time| time <= dest_time))
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn unique_temp_path(dest: &Path, tag: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    dest.with_extension(format!("{tag}.{}.{seq}.png", std::process::id()))
}

fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> bool {
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let deadline = Instant::now() + timeout;
    let mut poll = SUBPROCESS_POLL_START;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(poll.min(deadline.saturating_duration_since(Instant::now())));
                poll = (poll * 2).min(SUBPROCESS_POLL_MAX);
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn sips_to_png(source: &Path, dest: &Path) -> bool {
    if !source.is_file() {
        return false;
    }
    let tmp = unique_temp_path(dest, "part");
    let mut cmd = Command::new("sips");
    cmd.args(["-s", "format", "png", "-z", ICON_PX, ICON_PX])
        .arg(source)
        .arg("--out")
        .arg(&tmp);
    let ok = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT)
        && tmp.is_file()
        && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

fn workspace_icon_png(bundle: &Path, dest: &Path) -> bool {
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
    let ok = run_with_timeout(&mut cmd, SUBPROCESS_TIMEOUT) && full.is_file();
    let resized = ok && sips_to_png(&full, dest);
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
    fn resolves_app_bundle_and_rejects_non_apps() {
        assert_eq!(
            resolve_app_bundle("/Applications/FastNet.app/Contents/MacOS/fastnet"),
            Some(PathBuf::from("/Applications/FastNet.app"))
        );
        assert_eq!(
            resolve_app_bundle("/Applications/FastNet.app"),
            Some(PathBuf::from("/Applications/FastNet.app"))
        );
        assert!(resolve_app_bundle("/tmp/notes.txt").is_none());
        assert!(cached_app_icon("").is_empty());
        assert!(cached_app_icon("/tmp/notes.txt").is_empty());
    }

    #[test]
    fn action_icons_memoize_lock_free_and_preserve_fallbacks() {
        for key in ["copy", "copy-absolute", "filename", "folder", ""] {
            assert!(resolve_action_icon_path(key).is_empty());
        }
        let finder = resolve_action_icon_path("finder");
        let _ = (
            resolve_action_icon_path("vscode"),
            resolve_action_icon_path("terminal"),
        );
        let _held = icon_cache().lock().expect("icon cache mutex");
        assert_eq!(resolve_action_icon_path("finder"), finder);
        drop(_held);
        prefetch_action_icons();
    }

    #[cfg(unix)]
    #[test]
    fn subprocess_runner_kills_timed_out_children() {
        assert!(run_with_timeout(
            &mut Command::new("true"),
            SUBPROCESS_TIMEOUT
        ));
        let start = Instant::now();
        let mut slow = Command::new("sleep");
        slow.arg("5");
        assert!(!run_with_timeout(&mut slow, Duration::from_millis(50)));
        assert!(start.elapsed() < Duration::from_secs(1));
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
        let resources = root.join("Demo.app/Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(
            root.join("Demo.app/Contents/Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?><plist><dict>
<key>CFBundleIconFile</key><string>AppIcon</string></dict></plist>"#,
        )
        .unwrap();
        std::fs::write(resources.join("AppIcon.png"), TINY_PNG).unwrap();
        let bundle = root.join("Demo.app").to_string_lossy().into_owned();
        let first = cached_app_icon(&bundle);
        assert!(first.ends_with(".png") && std::fs::read(&first).unwrap().starts_with(b"\x89PNG"));
        assert_eq!(first, cached_app_icon(&bundle));
        let _ = std::fs::remove_dir_all(&root);
    }
}
