#![allow(unused_imports)]
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use super::*;

#[cfg(test)]
thread_local! {
    static PREVIEW_CACHE_DIR_OVERRIDE: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Points preview caching at a test directory and restores the previous override on drop.
#[cfg(test)]
pub(super) struct PreviewCacheDirGuard {
    pub(super) previous: Option<PathBuf>,
}

#[cfg(test)]
impl PreviewCacheDirGuard {
    pub(super) fn set(dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&dir);
        let previous = PREVIEW_CACHE_DIR_OVERRIDE.with(|slot| slot.borrow_mut().replace(dir));
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for PreviewCacheDirGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        PREVIEW_CACHE_DIR_OVERRIDE.with(|slot| {
            *slot.borrow_mut() = previous;
        });
    }
}

pub(super) fn cache_dir() -> PathBuf {
    let dir = preview_cache_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg(test)]
pub(super) fn preview_cache_dir() -> PathBuf {
    PREVIEW_CACHE_DIR_OVERRIDE
        .with(|slot| slot.borrow().clone())
        .unwrap_or_else(fallback_preview_cache_dir)
}

#[cfg(test)]
pub(super) fn fallback_preview_cache_dir() -> PathBuf {
    use std::sync::OnceLock;
    static FALLBACK: OnceLock<tempfile::TempDir> = OnceLock::new();
    FALLBACK
        .get_or_init(|| tempfile::tempdir().expect("preview cache tempdir"))
        .path()
        .join("spark")
        .join("previews")
}

#[cfg(not(test))]
pub(super) fn preview_cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("spark")
        .join("previews")
}

pub(crate) fn preview_cache_dir_fingerprint() -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    let dir = preview_cache_dir();
    mix_preview_hash(&mut hash, dir.as_os_str().as_encoded_bytes());
    hash
}

pub(super) fn cache_path(source: &Path, page: u32) -> std::io::Result<PathBuf> {
    let verified = verify_preview_target(source)
        .map_err(|msg| std::io::Error::new(std::io::ErrorKind::InvalidInput, msg))?;
    let meta = verified.metadata;
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok());
    let secs = modified.map(|time| time.as_secs()).unwrap_or(0);
    let nanos = modified.map(|time| time.subsec_nanos()).unwrap_or(0);
    let identity = std::fs::canonicalize(&verified.resolved_path).unwrap_or(verified.resolved_path);
    let mut hash = 0xcbf29ce484222325u64;
    mix_hash(&mut hash, identity.as_os_str().as_encoded_bytes());
    mix_hash(&mut hash, &secs.to_le_bytes());
    mix_hash(&mut hash, &nanos.to_le_bytes());
    mix_hash(&mut hash, &meta.len().to_le_bytes());
    mix_hash(&mut hash, &page.to_le_bytes());
    Ok(cache_dir().join(format!("{hash:016x}.png")))
}

pub(crate) fn mix_preview_hash(hash: &mut u64, bytes: &[u8]) {
    mix_hash(hash, bytes);
}

pub(super) fn mix_hash(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    *hash ^= 0xff;
}

pub(super) fn cache_hit_regular_file(dest: &Path) -> bool {
    std::fs::symlink_metadata(dest)
        .is_ok_and(|meta| !meta.file_type().is_symlink() && meta.is_file() && meta.len() > 0)
}

pub(super) fn atomic_write(final_path: &Path, bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() as u64 > MAX_DIRECT_IMAGE_BYTES {
        return false;
    }
    let parent = final_path.parent().unwrap_or_else(|| Path::new("."));
    let _ = std::fs::create_dir_all(parent);
    if std::fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink()) {
        return false;
    }
    if std::fs::symlink_metadata(final_path).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = std::fs::remove_file(final_path);
    }
    let part = part_path(final_path);
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = match opts.open(&part) {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&part);
        return false;
    }
    drop(file);
    if std::fs::rename(&part, final_path).is_err() {
        let _ = std::fs::remove_file(&part);
        return false;
    }
    true
}

pub(super) fn part_path(final_path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let stem = final_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("preview");
    final_path.with_file_name(format!("{stem}.part.{}.{seq}.png", std::process::id()))
}

pub(super) fn cached_render(
    path: &Path,
    page: u32,
    render: impl FnOnce() -> Option<Vec<u8>>,
) -> Option<PathBuf> {
    let dest = cache_path(path, page).ok()?;
    if cache_hit_regular_file(&dest) {
        return Some(dest);
    }
    let bytes = render()?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() as u64 > MAX_DIRECT_IMAGE_BYTES {
        return None;
    }
    if atomic_write(&dest, &bytes) {
        Some(dest)
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
pub(super) fn platform_image_size(path: &Path) -> Option<(u32, u32)> {
    macos::image_size(path)
}

pub(super) fn platform_pdf(path: &Path, page: u32) -> Option<(u32, u32, String, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::pdf_preview(path, page)
    }
    #[cfg(target_os = "linux")]
    {
        linux::pdf_preview(path, page)
    }
    #[cfg(target_os = "windows")]
    {
        windows::pdf_preview(path, page)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = (path, page);
        None
    }
}

pub(super) fn platform_quicklook(path: &Path) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        macos::quicklook_png(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::thumbnail_png(path)
    }
    #[cfg(target_os = "windows")]
    {
        windows::shell_thumbnail_png(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        let _ = path;
        None
    }
}

pub(super) fn platform_media(path: &Path) -> Option<(u64, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::media_info(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        ffprobe_media(path)
    }
}
