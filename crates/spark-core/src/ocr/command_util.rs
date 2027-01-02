//! Bounded subprocess execution, kill-on-drop child guard, safe CLI path escaping,
//! and poison-safe Tesseract fallback handling.

#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::guard::{MAX_OCR_STDERR_BYTES, MAX_OCR_STDOUT_BYTES};

const MAX_PIPE_DISCARD_BYTES: usize = 8 * 1024 * 1024;
const TESSERACT_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) struct BoundedOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) stdout_truncated: bool,
    pub(crate) stderr_truncated: bool,
}

struct KillChildOnDrop {
    child: Child,
    armed: bool,
}

impl KillChildOnDrop {
    fn new(child: Child) -> Self {
        Self { child, armed: true }
    }
}

impl Drop for KillChildOnDrop {
    fn drop(&mut self) {
        if !(self.armed) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

enum TesseractRun {
    Text(String),
    Missing,
    TimedOut,
    LanguageUnavailable(String),
    Failed(String),
}

pub(crate) fn command_on_path(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for directory in std::env::split_paths(&path_var) {
        if directory.join(name).is_file() {
            return true;
        }
        #[cfg(target_os = "windows")]
        if directory.join(format!("{name}.exe")).is_file() {
            return true;
        }
    }
    false
}

/// Prefixes relative paths starting with `-` with `./` so external CLI tools (`tesseract`,
/// `grim`, `import`, `spectacle`, `gnome-screenshot`) never treat filenames as CLI flags.
pub(crate) fn safe_cli_path_arg(path: &Path) -> Cow<'_, str> {
    let lossy = path.to_string_lossy();
    if lossy.starts_with('-') {
        Cow::Owned(format!("./{lossy}"))
    } else {
        lossy
    }
}

pub(crate) fn output_with_timeout_bounded(
    command: &mut Command,
    timeout: Duration,
    stdout_cap: usize,
    stderr_cap: usize,
) -> std::io::Result<BoundedOutput> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = command.spawn()?;
    let mut guard = KillChildOnDrop::new(child);
    let stdout = guard.child.stdout.take();
    let stderr = guard.child.stderr.take();
    let stdout_thread = std::thread::spawn(move || drain_pipe_bounded(stdout, stdout_cap));
    let stderr_thread = std::thread::spawn(move || drain_pipe_bounded(stderr, stderr_cap));
    let started = Instant::now();
    let status = loop {
        match guard.child.try_wait() {
            Ok(Some(status)) => {
                guard.armed = false;
                break status;
            }
            Ok(None) if started.elapsed() >= timeout => {
                let _ = guard.child.kill();
                let _ = guard.child.wait();
                guard.armed = false;
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("command timed out after {}ms", timeout.as_millis()),
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(err) => {
                let _ = guard.child.kill();
                let _ = guard.child.wait();
                guard.armed = false;
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(err);
            }
        }
    };
    let (stdout, stdout_truncated) = stdout_thread.join().unwrap_or_default();
    let (stderr, stderr_truncated) = stderr_thread.join().unwrap_or_default();
    Ok(BoundedOutput {
        status,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
    })
}

pub(crate) fn output_with_timeout(
    command: &mut Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    let bounded =
        output_with_timeout_bounded(command, timeout, MAX_OCR_STDOUT_BYTES, MAX_OCR_STDERR_BYTES)?;
    Ok(std::process::Output {
        status: bounded.status,
        stdout: bounded.stdout,
        stderr: bounded.stderr,
    })
}

pub(crate) fn drain_pipe_bounded(pipe: Option<impl Read>, cap: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return (buf, false);
    };
    let _ = (&mut pipe)
        .take(cap.saturating_add(1) as u64)
        .read_to_end(&mut buf);
    if buf.len() <= cap {
        return (buf, false);
    }
    buf.truncate(cap);
    // Drain excess output into a small scratch slice so the child cannot deadlock on a full
    // OS pipe buffer while finishing.
    let mut scratch = [0u8; 8 * 1024];
    let mut discarded = 0usize;
    while discarded < MAX_PIPE_DISCARD_BYTES {
        match pipe.read(&mut scratch) {
            Ok(0) | Err(_) => break,
            Ok(n) => discarded = discarded.saturating_add(n),
        }
    }
    (buf, true)
}

fn preferred_tesseract_lang() -> &'static Mutex<&'static str> {
    static LANG: OnceLock<Mutex<&'static str>> = OnceLock::new();
    LANG.get_or_init(|| Mutex::new("chi_sim+eng"))
}

pub(crate) fn recognize_tesseract(path: &Path) -> anyhow::Result<Option<String>> {
    let primary = *preferred_tesseract_lang()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    match run_tesseract(path, primary) {
        TesseractRun::Text(text) => Ok(Some(text)),
        TesseractRun::Missing => Ok(None),
        TesseractRun::TimedOut => {
            anyhow::bail!("tesseract timed out after {}s", TESSERACT_TIMEOUT.as_secs())
        }
        TesseractRun::Failed(err) if primary == "eng" => {
            anyhow::bail!("tesseract failed: {err}")
        }
        TesseractRun::LanguageUnavailable(first) | TesseractRun::Failed(first) => {
            if primary == "eng" {
                anyhow::bail!("tesseract failed: {first}");
            }
            match run_tesseract(path, "eng") {
                TesseractRun::Text(text) => {
                    // Remember `eng` when `chi_sim` traineddata is absent so subsequent OCR calls
                    // avoid spawning a failing subprocess first.
                    if looks_like_missing_traineddata(&first) {
                        *preferred_tesseract_lang()
                            .lock()
                            .unwrap_or_else(|e| e.into_inner()) = "eng";
                    }
                    Ok(Some(text))
                }
                TesseractRun::Missing => Ok(None),
                TesseractRun::TimedOut => anyhow::bail!(
                    "tesseract timed out after {}s (earlier: {first})",
                    TESSERACT_TIMEOUT.as_secs()
                ),
                TesseractRun::LanguageUnavailable(second) | TesseractRun::Failed(second) => {
                    anyhow::bail!("tesseract failed: {second} (earlier: {first})")
                }
            }
        }
    }
}

fn looks_like_missing_traineddata(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    lower.contains("traineddata")
        || lower.contains("failed loading language")
        || lower.contains("data file")
}

fn run_tesseract(path: &Path, lang: &str) -> TesseractRun {
    let safe_path = safe_cli_path_arg(path);
    let mut command = Command::new("tesseract");
    command
        .arg(safe_path.as_ref())
        .arg("stdout")
        .args(["-l", lang])
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match output_with_timeout_bounded(
        &mut command,
        TESSERACT_TIMEOUT,
        MAX_OCR_STDOUT_BYTES,
        MAX_OCR_STDERR_BYTES,
    ) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => TesseractRun::Missing,
        Err(err) if err.kind() == std::io::ErrorKind::TimedOut => TesseractRun::TimedOut,
        Err(err) => TesseractRun::Failed(err.to_string()),
        Ok(output) if output.status.success() => {
            TesseractRun::Text(normalize_ocr_text(&output.stdout))
        }
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr = stderr.trim();
            let status = output.status;
            let detail = if stderr.is_empty() {
                format!("tesseract exited with {status}")
            } else {
                format!("tesseract exited with {status}: {stderr}")
            };
            if looks_like_missing_traineddata(&detail) {
                TesseractRun::LanguageUnavailable(detail)
            } else {
                TesseractRun::Failed(detail)
            }
        }
    }
}

pub(crate) fn normalize_ocr_text(bytes: &[u8]) -> String {
    let capped = if bytes.len() > MAX_OCR_STDOUT_BYTES {
        &bytes[..MAX_OCR_STDOUT_BYTES]
    } else {
        bytes
    };
    let text = decode_output(capped);
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let trimmed = line.trim_end_matches('\r').trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }
    lines.join("\n")
}

fn decode_output(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16_le(&bytes[2..]);
    }
    if looks_like_utf16_le(bytes) {
        return decode_utf16_le(bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(valid) => valid.to_string(),
        Err(err) if err.error_len().is_none() => {
            String::from_utf8_lossy(&bytes[..err.valid_up_to()]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn looks_like_utf16_le(bytes: &[u8]) -> bool {
    if bytes.len() < 8 || !bytes.len().is_multiple_of(2) {
        return false;
    }
    let pairs = bytes.len() / 2;
    let zeros = bytes
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|byte| **byte == 0)
        .count();
    zeros * 4 >= pairs * 3
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let (chunks, _) = bytes.as_chunks::<2>();
    let units = chunks
        .iter()
        .map(|chunk| u16::from_le_bytes(*chunk))
        .collect::<Vec<_>>();
    String::from_utf16_lossy(&units)
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
