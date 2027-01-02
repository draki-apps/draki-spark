//! Cross-platform cached application icon extraction for macOS, Linux (GNOME), and Windows.
//!
//! Extraction runs off the UI thread (search snapshots are built on the Tokio
//! runtime) outside the global cache mutex and is memoized so subsequent queries
//! hit in-memory or on-disk PNG caches directly.

mod cache;
mod freedesktop;
mod linux;
mod macos;
mod png;
#[cfg(target_os = "windows")]
mod win32;
mod windows;

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod tests;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

use cache::IconCache;

pub(super) const SUBPROCESS_TIMEOUT: Duration = Duration::from_secs(2);
const SUBPROCESS_POLL_START: Duration = Duration::from_millis(2);
const SUBPROCESS_POLL_MAX: Duration = Duration::from_millis(20);
pub(super) const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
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
            .get_or_init(|| platform_action_icon("finder"))
            .clone(),
        "vscode" => VSCODE
            .get_or_init(|| platform_action_icon("vscode"))
            .clone(),
        "terminal" => TERMINAL
            .get_or_init(|| platform_action_icon("terminal"))
            .clone(),
        _ => String::new(),
    }
}

fn platform_action_icon(icon_key: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        macos::action_icon(icon_key)
    }
    #[cfg(target_os = "linux")]
    {
        linux::action_icon(icon_key)
    }
    #[cfg(target_os = "windows")]
    {
        windows::action_icon(icon_key)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = icon_key;
        String::new()
    }
}

pub fn cached_app_icon(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let now = Instant::now();
    {
        let cache = icon_cache().read().expect("app icon cache rwlock poisoned");
        if let Some(hit) = cache.get(trimmed, now) {
            return hit.to_owned();
        }
    }
    let Some(target) = PlatformTarget::resolve(trimmed) else {
        let mut cache = icon_cache()
            .write()
            .expect("app icon cache rwlock poisoned");
        cache.insert_miss(trimmed.to_owned(), Instant::now());
        return String::new();
    };
    let canonical_key = target.cache_lookup_key();
    if canonical_key != trimmed {
        let canonical_hit = {
            let cache = icon_cache().read().expect("app icon cache rwlock poisoned");
            cache.get(&canonical_key, now).map(str::to_owned)
        };
        if let Some(owned) = canonical_hit {
            let mut cache = icon_cache()
                .write()
                .expect("app icon cache rwlock poisoned");
            if owned.is_empty() {
                cache.insert_miss(trimmed.to_owned(), Instant::now());
                return String::new();
            }
            return cache.insert_hit(trimmed.to_owned(), owned);
        }
    }
    // Render outside the global lock so concurrent lookups never serialize behind OS extractors.
    let rendered = target.render().unwrap_or_default();
    let settled_at = Instant::now();
    let mut cache = icon_cache()
        .write()
        .expect("app icon cache rwlock poisoned");
    if rendered.is_empty() {
        if canonical_key != trimmed {
            cache.insert_miss(canonical_key, settled_at);
        }
        cache.insert_miss(trimmed.to_owned(), settled_at);
        cache.positive_value(trimmed).unwrap_or_default()
    } else if canonical_key != trimmed {
        let canonical = cache.insert_hit(canonical_key, rendered);
        cache.insert_hit(trimmed.to_owned(), canonical)
    } else {
        cache.insert_hit(trimmed.to_owned(), rendered)
    }
}

fn icon_cache() -> &'static RwLock<IconCache> {
    static CACHE: OnceLock<RwLock<IconCache>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(IconCache::new()))
}

enum PlatformTarget {
    #[cfg(target_os = "macos")]
    MacOs(PathBuf),
    #[cfg(target_os = "linux")]
    Linux(linux::LinuxIconTarget),
    #[cfg(target_os = "windows")]
    Windows(windows::NormalizedWindowsTarget),
}

impl PlatformTarget {
    fn resolve(path: &str) -> Option<Self> {
        #[cfg(target_os = "macos")]
        {
            macos::resolve_target(path).map(Self::MacOs)
        }
        #[cfg(target_os = "linux")]
        {
            linux::resolve_target(path).map(Self::Linux)
        }
        #[cfg(target_os = "windows")]
        {
            windows::resolve_target(path).map(Self::Windows)
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = path;
            None
        }
    }

    fn cache_lookup_key(&self) -> String {
        match self {
            #[cfg(target_os = "macos")]
            Self::MacOs(bundle) => bundle.to_string_lossy().into_owned(),
            #[cfg(target_os = "linux")]
            Self::Linux(target) => target.cache_lookup_key(),
            #[cfg(target_os = "windows")]
            Self::Windows(target) => target.cache_key.clone(),
        }
    }

    fn render(&self) -> Option<String> {
        match self {
            #[cfg(target_os = "macos")]
            Self::MacOs(bundle) => macos::render_cached_icon(bundle),
            #[cfg(target_os = "linux")]
            Self::Linux(target) => linux::render_cached_icon(target),
            #[cfg(target_os = "windows")]
            Self::Windows(target) => windows::render_cached_icon(target),
        }
    }
}

pub(super) fn cache_destination(key: &str) -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("app-icons")
        .join(format!("{}.png", cache_key(key)))
}

pub(super) fn cache_key(path: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in path.as_bytes() {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub(super) fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub(super) fn unique_temp_path(dest: &Path, tag: &str) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    dest.with_extension(format!("{tag}.{}.{seq}.png", std::process::id()))
}

pub(super) fn is_png_file(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 8];
    file.read_exact(&mut header).is_ok() && &header == PNG_MAGIC
}

pub(super) fn atomic_copy_file(source: &Path, dest: &Path, tag: &str) -> bool {
    let Some(parent) = dest.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let tmp = unique_temp_path(dest, tag);
    let ok = std::fs::copy(source, &tmp).is_ok() && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(super) fn atomic_write_bytes(dest: &Path, tag: &str, bytes: &[u8]) -> bool {
    let Some(parent) = dest.parent() else {
        return false;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return false;
    }
    let tmp = unique_temp_path(dest, tag);
    let ok = std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, dest).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
    }
    ok
}

pub(super) fn run_with_timeout(cmd: &mut Command, timeout: Duration) -> bool {
    let Ok(mut child) = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    wait_child(&mut child, timeout)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) const MAX_SUBPROCESS_STDOUT_BYTES: u64 = 64 * 1024;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(super) fn run_stdout_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = (&mut stdout)
            .take(MAX_SUBPROCESS_STDOUT_BYTES)
            .read_to_end(&mut buf);
        let mut sink = [0_u8; 4096];
        while matches!(stdout.read(&mut sink), Ok(n) if n > 0) {}
        buf
    });
    let ok = wait_child(&mut child, timeout);
    let mut bytes = reader.join().ok()?;
    if !ok {
        return None;
    }
    match String::from_utf8(bytes) {
        Ok(text) => Some(text),
        Err(err) => {
            let valid = err.utf8_error().valid_up_to();
            bytes = err.into_bytes();
            if bytes.len() as u64 == MAX_SUBPROCESS_STDOUT_BYTES && valid + 4 >= bytes.len() {
                bytes.truncate(valid);
                return String::from_utf8(bytes).ok();
            }
            None
        }
    }
}

fn wait_child(child: &mut std::process::Child, timeout: Duration) -> bool {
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
