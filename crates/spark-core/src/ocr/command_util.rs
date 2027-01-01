#![allow(unused_imports)]
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

enum TesseractRun {
    Text(String),
    Missing,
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

pub(crate) fn output_with_timeout(
    command: &mut Command,
    timeout: Duration,
) -> std::io::Result<std::process::Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || drain_pipe(stdout));
    let stderr_thread = std::thread::spawn(move || drain_pipe(stderr));
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "command timed out",
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(err);
            }
        }
    };
    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn drain_pipe(pipe: Option<impl std::io::Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(mut pipe) = pipe {
        let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
    }
    buf
}

pub(crate) fn recognize_tesseract(path: &Path) -> anyhow::Result<Option<String>> {
    match run_tesseract(path, "chi_sim+eng") {
        TesseractRun::Text(text) => Ok(Some(text)),
        TesseractRun::Missing => Ok(None),
        TesseractRun::Failed(first) => match run_tesseract(path, "eng") {
            TesseractRun::Text(text) => Ok(Some(text)),
            TesseractRun::Missing => Ok(None),
            TesseractRun::Failed(second) => {
                anyhow::bail!("tesseract failed: {second} (earlier: {first})")
            }
        },
    }
}

fn run_tesseract(path: &Path, lang: &str) -> TesseractRun {
    let mut command = Command::new("tesseract");
    command
        .arg(path)
        .arg("stdout")
        .args(["-l", lang])
        .stdin(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match output_with_timeout(&mut command, Duration::from_secs(20)) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => TesseractRun::Missing,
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
            TesseractRun::Failed(detail)
        }
    }
}

pub(crate) fn normalize_ocr_text(bytes: &[u8]) -> String {
    let text = decode_output(bytes);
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
    String::from_utf8_lossy(bytes).into_owned()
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
