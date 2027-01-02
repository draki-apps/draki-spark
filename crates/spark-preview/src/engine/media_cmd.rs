#![allow(unused_imports)]
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "macos"))]
use std::process::{Child, Command, Stdio};
use std::time::Duration;
#[cfg(not(target_os = "macos"))]
use std::time::Instant;

#[cfg(not(target_os = "macos"))]
use super::fs_guard::safe_cli_path_arg;
use super::*;

pub(super) fn cached_media_image(path: &Path, video: bool) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let _ = video;
        cached_render(path, 0, || platform_quicklook(path))
    }
    #[cfg(not(target_os = "macos"))]
    {
        if !video {
            return cached_render(path, 0, || platform_quicklook(path));
        }
        cached_render(path, 0, || {
            platform_quicklook(path).or_else(|| ffmpeg_poster(path))
        })
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn ffprobe_media(path: &Path) -> Option<(u64, u32, u32)> {
    let path_text = safe_cli_path_arg(path);
    let output = run_command(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration:stream=width,height",
            "-of",
            "default=noprint_wrappers=1",
            "-i",
            path_text.as_ref(),
        ],
        PROBE_TIMEOUT,
    )?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let parsed = parse_ffprobe(&text);
    (parsed.0 > 0 || parsed.1 > 0 || parsed.2 > 0).then_some(parsed)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn parse_ffprobe(text: &str) -> (u64, u32, u32) {
    let mut duration_ms = 0u64;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut pending_width = 0u32;
    for line in text.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("width=") {
            pending_width = value.parse().unwrap_or(0);
        } else if let Some(value) = line.strip_prefix("height=") {
            let pending_height = value.parse().unwrap_or(0);
            if width == 0 && height == 0 && pending_width > 0 && pending_height > 0 {
                width = pending_width;
                height = pending_height;
            }
            pending_width = 0;
        } else if let Some(value) = line.strip_prefix("duration=")
            && let Ok(seconds) = value.parse::<f64>()
            && seconds.is_finite()
            && seconds > 0.0
        {
            duration_ms = (seconds * 1000.0).round() as u64;
        }
    }
    (duration_ms, width, height)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn ffmpeg_poster(path: &Path) -> Option<Vec<u8>> {
    ffmpeg_frame(path, "1").or_else(|| ffmpeg_frame(path, "0"))
}

#[cfg(not(target_os = "macos"))]
pub(super) fn ffmpeg_frame(path: &Path, seek: &str) -> Option<Vec<u8>> {
    let dest = temp_preview_path("png");
    let dest_text = safe_cli_path_arg(&dest);
    let path_text = safe_cli_path_arg(path);
    let output = run_command(
        "ffmpeg",
        &[
            "-y",
            "-ss",
            seek,
            "-i",
            path_text.as_ref(),
            "-frames:v",
            "1",
            "-vf",
            "scale=1024:-2",
            dest_text.as_ref(),
        ],
        RENDER_TIMEOUT,
    );
    let bytes = read_png_file(&dest);
    let _ = std::fs::remove_file(&dest);
    output
        .is_some_and(|out| out.status.success())
        .then_some(bytes)
        .flatten()
}

#[cfg(not(target_os = "macos"))]
struct KillOnDrop {
    child: Child,
    armed: bool,
}

#[cfg(not(target_os = "macos"))]
impl KillOnDrop {
    fn new(child: Child) -> Self {
        Self { child, armed: true }
    }
}

#[cfg(not(target_os = "macos"))]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        if !(self.armed) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn run_command(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Option<std::process::Output> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd.spawn().ok()?;
    let mut guard = KillOnDrop::new(child);
    let stdout = guard.child.stdout.take();
    let stderr = guard.child.stderr.take();
    finish_command(&mut guard, stdout, stderr, timeout)
}

#[cfg(not(target_os = "macos"))]
fn finish_command(
    guard: &mut KillOnDrop,
    stdout: Option<std::process::ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    timeout: Duration,
) -> Option<std::process::Output> {
    let stdout_handle = std::thread::spawn(move || read_capped_pipe(stdout, 4 * 1024 * 1024));
    let stderr_handle = std::thread::spawn(move || read_capped_pipe(stderr, 256 * 1024));
    let started = Instant::now();
    let status = loop {
        match guard.child.try_wait() {
            Ok(Some(status)) => {
                guard.armed = false;
                break Some(status);
            }
            Ok(None) if started.elapsed() >= timeout => {
                let _ = guard.child.kill();
                let _ = guard.child.wait();
                guard.armed = false;
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => {
                let _ = guard.child.kill();
                let _ = guard.child.wait();
                guard.armed = false;
                break None;
            }
        }
    };
    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    status.map(|status| std::process::Output {
        status,
        stdout,
        stderr,
    })
}

#[cfg(not(target_os = "macos"))]
pub(super) fn read_capped_pipe<R: Read>(pipe: Option<R>, cap: usize) -> Vec<u8> {
    let mut buffer = Vec::new();
    let Some(mut pipe) = pipe else {
        return buffer;
    };
    let _ = (&mut pipe).take(cap as u64).read_to_end(&mut buffer);
    // Drain up to 4 MiB of residual bytes into a small scratch slice so the child cannot
    // deadlock on a full pipe buffer before exiting.
    let mut discard = [0u8; 8 * 1024];
    let mut drained = 0usize;
    while drained < 4 * 1024 * 1024 {
        match pipe.read(&mut discard) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained = drained.saturating_add(n),
        }
    }
    buffer
}

pub(super) fn wav_file_duration(path: &Path) -> Option<u64> {
    let bytes = read_prefix(path, 64 * 1024)?;
    wav_duration_ms(&bytes)
}

pub(super) fn wav_duration_ms(data: &[u8]) -> Option<u64> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0u16;
    let mut bits = 0u16;
    let mut data_len = None;
    while offset + 8 <= data.len() {
        let id = &data[offset..offset + 4];
        let size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().ok()?) as usize;
        let body = offset + 8;
        if id == b"fmt " && size >= 16 && body + 16 <= data.len() {
            channels = u16::from_le_bytes([data[body + 2], data[body + 3]]);
            sample_rate = u32::from_le_bytes(data[body + 4..body + 8].try_into().ok()?);
            bits = u16::from_le_bytes([data[body + 14], data[body + 15]]);
        } else if id == b"data" {
            data_len = Some(u64::from(size as u32));
            break;
        }
        let padded = size + (size & 1);
        offset = body.checked_add(padded)?;
    }
    let data_len = data_len?;
    if sample_rate == 0 || channels == 0 || bits < 8 {
        return None;
    }
    let bytes_per_second = u64::from(sample_rate) * u64::from(channels) * (u64::from(bits) / 8);
    if bytes_per_second == 0 {
        return None;
    }
    Some(data_len.saturating_mul(1000) / bytes_per_second)
}

pub(super) fn zip_summary(listing: &ZipListing, total_bytes: u64) -> String {
    let count = if listing.entry_count_capped {
        "4,096+ items".to_string()
    } else {
        let total = listing.entries.len();
        let noun = if total == 1 { "item" } else { "items" };
        format!("{total} {noun}")
    };
    let mut summary = format!(
        "{count} · {} uncompressed · {} archive",
        format_byte_size(listing.uncompressed),
        format_byte_size(total_bytes)
    );
    if let Some(suffix) = zip_bomb_suffix(listing.uncompressed, listing.compressed) {
        summary.push_str(&suffix);
    }
    summary
}

pub(super) fn zip_bomb_suffix(uncompressed: u64, compressed: u64) -> Option<String> {
    let ratio = uncompressed.checked_div(compressed).unwrap_or(u64::MAX);
    let suspicious = uncompressed > ZIP_BOMB_ABSOLUTE
        || (uncompressed > ZIP_BOMB_UNCOMPRESSED && ratio > ZIP_BOMB_RATIO);
    if !suspicious {
        return None;
    }
    let label = if compressed == 0 {
        "∞:1".to_string()
    } else {
        format!("{ratio}:1")
    };
    Some(format!(" · ⚠ Suspected ZIP bomb (ratio {label})"))
}
