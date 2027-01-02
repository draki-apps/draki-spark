//! Tesseract CLI. The image path is one argv element, never a shell string.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const MAX_TESSERACT_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

pub(super) fn recognize_tesseract(path: &Path) -> anyhow::Result<String> {
    if !path.is_file() {
        anyhow::bail!("image file does not exist: {}", path.display());
    }
    match run(path, "chi_sim+eng") {
        Run::Text(text) => Ok(text),
        Run::Missing => Ok(String::new()),
        Run::Failed(first) => match run(path, "eng") {
            Run::Text(text) => Ok(text),
            Run::Missing => Ok(String::new()),
            Run::Failed(second) => {
                anyhow::bail!("tesseract failed: {second} (earlier: {first})")
            }
        },
    }
}

enum Run {
    Text(String),
    Missing,
    Failed(String),
}

fn run(path: &Path, lang: &str) -> Run {
    let mut command = Command::new("tesseract");
    command
        .arg(path)
        .arg("stdout")
        .args(["-l", lang])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    match output_with_timeout(&mut command) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Run::Missing,
        Err(err) => Run::Failed(err.to_string()),
        Ok(output) if output.status.success() => Run::Text(normalize(&output.stdout)),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr = stderr.trim();
            let status = output.status;
            if stderr.is_empty() {
                Run::Failed(format!("tesseract exited with {status}"))
            } else {
                Run::Failed(format!("tesseract exited with {status}: {stderr}"))
            }
        }
    }
}

fn normalize(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    text.lines()
        .map(|line| line.trim_end_matches('\r').trim())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn output_with_timeout(command: &mut Command) -> std::io::Result<std::process::Output> {
    use std::thread;
    use std::time::Instant;

    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_task = thread::spawn(move || drain(stdout));
    let stderr_task = thread::spawn(move || drain(stderr));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= Duration::from_secs(20) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "tesseract timed out",
                ));
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                return Err(err);
            }
        }
    };
    Ok(std::process::Output {
        status,
        stdout: stdout_task.join().unwrap_or_default(),
        stderr: stderr_task.join().unwrap_or_default(),
    })
}

fn drain(pipe: Option<impl Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return buf;
    };
    let _ = (&mut pipe)
        .take(MAX_TESSERACT_OUTPUT_BYTES as u64)
        .read_to_end(&mut buf);
    if buf.len() >= MAX_TESSERACT_OUTPUT_BYTES {
        let mut discard = [0u8; 4096];
        while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {}
    }
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_ocr_lines() {
        let text = normalize(b"\xef\xbb\xbf Hello \r\n\nWorld\n");
        assert_eq!(text, "Hello\nWorld");
    }

    #[test]
    fn missing_image_is_an_error_before_tesseract_starts() {
        let err = recognize_tesseract(Path::new("/no/such/spark-ocr-image.png")).unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }
}
