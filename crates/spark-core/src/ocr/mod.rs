//! Clipboard image capture and offline OCR.
//!
//! macOS uses AppKit for pasteboard images and the Vision framework for on-device text
//! recognition. Windows reads the clipboard and uses `Windows.Media.Ocr`, falling back to
//! the `tesseract` CLI. Linux reads `wl-paste` or `xclip` and recognizes text with
//! `tesseract`. Region capture invokes the platform tool directly, with no shell.

#![allow(unused_imports)]
#[allow(unused_imports)]
use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod command_util;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod linux_child;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", test))]
mod portal;
#[cfg(all(test, target_os = "macos"))]
mod render;
#[cfg(test)]
mod tests_1;
#[cfg(test)]
mod tests_support;
#[cfg(target_os = "windows")]
mod windows;

/// Reads a PNG image from the system clipboard.
///
/// Returns `None` when the clipboard has no image, the bytes are not a PNG, or this platform
/// has no supported reader.
pub fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        macos::read_clipboard_png()
    }
    #[cfg(target_os = "windows")]
    {
        windows::read_clipboard_png()
    }
    #[cfg(target_os = "linux")]
    {
        linux::read_clipboard_png()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Reads a PNG image from the macOS general pasteboard.
///
/// Delegates to [`read_clipboard_png`]. The macOS AppKit reader is unchanged, and text-only
/// clipboards return immediately.
pub fn read_macos_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    read_clipboard_png()
}

/// Returns the pixel size stored in a PNG `IHDR` chunk.
///
/// The bytes must start with the PNG signature and a 13-byte `IHDR` chunk. Zero dimensions
/// and truncated or malformed headers return `None`.
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    const IHDR_LEN: usize = 33;
    if bytes.len() < IHDR_LEN || !bytes.starts_with(SIGNATURE) {
        return None;
    }
    let length = read_be_u32(bytes, 8)?;
    if length != 13 || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = read_be_u32(bytes, 16)?;
    let height = read_be_u32(bytes, 20)?;
    if width == 0 || height == 0 {
        return None;
    }
    Some((width, height))
}

fn read_be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk = bytes.get(offset..offset + 4)?;
    Some(u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
}

/// Reports whether an offline OCR backend is available on this platform.
///
/// macOS always has Vision. Linux looks for `tesseract`. Windows accepts Tesseract or the
/// built-in WinRT OCR engine.
pub fn ocr_backend_available() -> bool {
    if let Some(fixture) = crate::bdd_fixture::active()
        && fixture.ocr_text().is_some()
    {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(target_os = "linux")]
    {
        linux::ocr_backend_available()
    }
    #[cfg(target_os = "windows")]
    {
        windows::ocr_backend_available()
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        false
    }
}

/// Recognizes text in an image file.
///
/// macOS uses the on-device Vision framework. Windows tries `Windows.Media.Ocr` and then
/// `tesseract`. Linux uses `tesseract`. A missing file is an error on every platform. When no
/// OCR backend is installed on Linux or Windows, this returns an empty string.
pub fn recognize_text_from_image(path: &Path) -> anyhow::Result<String> {
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(text) = fixture.ocr_text()
    {
        return Ok(text);
    }
    if !path.is_file() {
        let display = path.display();
        anyhow::bail!("image file does not exist: {display}");
    }
    #[cfg(target_os = "macos")]
    {
        macos::recognize(path)
    }
    #[cfg(target_os = "windows")]
    {
        windows::recognize(path)
    }
    #[cfg(target_os = "linux")]
    {
        linux::recognize(path)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        Ok(String::new())
    }
}

/// Runs [`recognize_text_from_image`] on Tokio's blocking pool.
///
/// Cancellation is checked before recognition starts and while the blocking task is joined.
/// Dropping the future does not abort an in-flight OCR request, but a cancelled token yields
/// an empty string instead of waiting. Must be polled inside a Tokio runtime.
pub async fn recognize_text_async(
    path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<String> {
    if cancel.is_cancelled() {
        return Ok(String::new());
    }
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(text) = fixture.ocr_text()
    {
        return Ok(text);
    }
    let cancel_for_task = cancel.clone();
    let task = tokio::task::spawn_blocking(move || {
        if cancel_for_task.is_cancelled() {
            return Ok(String::new());
        }
        recognize_text_from_image(&path)
    });
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Ok(String::new()),
        joined = task => match joined {
            Ok(result) => result,
            Err(err) => Err(anyhow::anyhow!("ocr task failed: {err}")),
        },
    }
}

/// Interactively captures a screen region and writes it to a new temporary PNG.
///
/// Returns `Ok(None)` when the user cancels the selection or `cancel` fires. The caller owns
/// the returned file.
pub async fn capture_screen_region_png(
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    if let Some(fixture) = crate::bdd_fixture::active()
        && fixture.ocr_text().is_some()
    {
        let out_path = unique_png("spark-bdd-capture");
        std::fs::write(&out_path, MINIMAL_1X1_PNG)?;
        return Ok(Some(out_path));
    }
    #[cfg(target_os = "macos")]
    {
        capture_macos(unique_png("spark-capture"), cancel).await
    }
    #[cfg(target_os = "linux")]
    {
        linux::capture(unique_png("spark-capture"), cancel).await
    }
    #[cfg(target_os = "windows")]
    {
        windows::capture(unique_png("spark-capture"), cancel).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        anyhow::bail!("interactive screen capture is not supported on this platform");
    }
}

const MINIMAL_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];

fn unique_png(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(1);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "{prefix}-{}-{nanos}-{sequence}.png",
        std::process::id()
    ))
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn captured_png(path: &Path) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut header = [0_u8; 33];
    let readable = std::io::Read::read_exact(&mut file, &mut header).is_ok();
    drop(file);
    if readable && png_dimensions(&header).is_some() {
        return true;
    }
    let _ = std::fs::remove_file(path);
    false
}

#[cfg(target_os = "macos")]
async fn capture_macos(
    out_path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    use anyhow::Context;

    if cancel.is_cancelled() {
        return Ok(None);
    }
    let mut child = tokio::process::Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x"])
        .arg(&out_path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("failed to launch screencapture")?;
    tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.start_kill();
            let _ = child.wait().await;
            let _ = std::fs::remove_file(&out_path);
            Ok(None)
        }
        status = child.wait() => {
            status.context("failed to wait for screencapture")?;
            if cancel.is_cancelled() {
                let _ = std::fs::remove_file(&out_path);
                return Ok(None);
            }
            if captured_png(&out_path) {
                Ok(Some(out_path))
            } else {
                Ok(None)
            }
        }
    }
}
