//! Windows.Media.Ocr via PowerShell. The image path is an environment variable, not script text.

use std::io::Read;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) const WINRT_OCR_TIMEOUT: Duration = Duration::from_secs(15);
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const MAX_WINRT_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn output_with_timeout(
    command: &mut Command,
    timeout: Duration,
    max_bytes: usize,
    label: &str,
) -> std::io::Result<std::process::Output> {
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_task = thread::spawn(move || drain_capped(stdout, max_bytes));
    let stderr_task = thread::spawn(move || drain_capped(stderr, max_bytes));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_task.join();
                let _ = stderr_task.join();
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("{label} timed out after {}ms", timeout.as_millis()),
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

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn drain_capped(pipe: Option<impl Read>, max_bytes: usize) -> Vec<u8> {
    let mut buf = Vec::new();
    let Some(mut pipe) = pipe else {
        return buf;
    };
    let _ = (&mut pipe).take(max_bytes as u64).read_to_end(&mut buf);
    if buf.len() >= max_bytes {
        let mut discard = [0u8; 4096];
        while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {}
    }
    buf
}

#[cfg(target_os = "windows")]
mod windows {
    use std::path::Path;
    use std::process::{Command, Stdio};

    use super::{MAX_WINRT_OUTPUT_BYTES, WINRT_OCR_TIMEOUT, output_with_timeout};

    const OCR_SCRIPT: &str = r"
        $ErrorActionPreference = 'Stop'
        $path = $env:SPARK_OCR_IMAGE_PATH
        if ([string]::IsNullOrWhiteSpace($path)) { exit 2 }
        Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null
        $null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
        $null = [Windows.Storage.FileAccessMode, Windows.Storage, ContentType = WindowsRuntime]
        $null = [Windows.Storage.Streams.IRandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]
        $null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
        $null = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
        $null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType = WindowsRuntime]
        $null = [Windows.Media.Ocr.OcrResult, Windows.Media.Ocr, ContentType = WindowsRuntime]
        $asTaskGeneric = $null
        foreach ($method in [System.WindowsRuntimeSystemExtensions].GetMethods()) {
            if ($method.Name -ne 'AsTask') { continue }
            $params = $method.GetParameters()
            if ($params.Length -ne 1) { continue }
            if ($params[0].ParameterType.Name -ne 'IAsyncOperation`1') { continue }
            $asTaskGeneric = $method
            break
        }
        if ($null -eq $asTaskGeneric) { exit 4 }
        $fileOp = [Windows.Storage.StorageFile]::GetFileFromPathAsync($path)
        $fileTask = $asTaskGeneric.MakeGenericMethod([Windows.Storage.StorageFile]).Invoke($null, @($fileOp))
        $fileTask.Wait() | Out-Null
        if ($fileTask.IsFaulted) { throw $fileTask.Exception }
        $file = $fileTask.Result
        $streamOp = $file.OpenAsync([Windows.Storage.FileAccessMode]::Read)
        $streamTask = $asTaskGeneric.MakeGenericMethod([Windows.Storage.Streams.IRandomAccessStream]).Invoke($null, @($streamOp))
        $streamTask.Wait() | Out-Null
        if ($streamTask.IsFaulted) { throw $streamTask.Exception }
        $stream = $streamTask.Result
        $decoderOp = [Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)
        $decoderTask = $asTaskGeneric.MakeGenericMethod([Windows.Graphics.Imaging.BitmapDecoder]).Invoke($null, @($decoderOp))
        $decoderTask.Wait() | Out-Null
        if ($decoderTask.IsFaulted) { throw $decoderTask.Exception }
        $decoder = $decoderTask.Result
        $bitmapOp = $decoder.GetSoftwareBitmapAsync()
        $bitmapTask = $asTaskGeneric.MakeGenericMethod([Windows.Graphics.Imaging.SoftwareBitmap]).Invoke($null, @($bitmapOp))
        $bitmapTask.Wait() | Out-Null
        if ($bitmapTask.IsFaulted) { throw $bitmapTask.Exception }
        $bitmap = $bitmapTask.Result
        $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
        if ($null -eq $engine) { exit 3 }
        $resultOp = $engine.RecognizeAsync($bitmap)
        $resultTask = $asTaskGeneric.MakeGenericMethod([Windows.Media.Ocr.OcrResult]).Invoke($null, @($resultOp))
        $resultTask.Wait() | Out-Null
        if ($resultTask.IsFaulted) { throw $resultTask.Exception }
        $result = $resultTask.Result
        $lines = New-Object System.Collections.Generic.List[string]
        foreach ($line in $result.Lines) {
            [void]$lines.Add([string]$line.Text)
        }
        $utf8 = New-Object System.Text.UTF8Encoding $false
        $payload = [string]::Join([char]10, $lines.ToArray())
        $bytes = $utf8.GetBytes($payload)
        $stdout = [Console]::OpenStandardOutput()
        $stdout.Write($bytes, 0, $bytes.Length)
        $stdout.Flush()
        exit 0
    ";

    pub(super) fn recognize(path: &Path) -> anyhow::Result<String> {
        if !path.is_file() {
            anyhow::bail!("image file does not exist: {}", path.display());
        }
        let inline = inline_powershell(OCR_SCRIPT);
        debug_assert!(
            !inline.contains('"'),
            "powershell script must not contain double quotes"
        );
        let mut command = Command::new("powershell");
        command
            .args(["-NoProfile", "-NonInteractive", "-STA", "-Command"])
            .arg(&inline)
            .env("SPARK_OCR_IMAGE_PATH", path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let output = output_with_timeout(
            &mut command,
            WINRT_OCR_TIMEOUT,
            MAX_WINRT_OUTPUT_BYTES,
            "Windows OCR",
        )
        .map_err(|err| anyhow::anyhow!("Windows OCR failed: {err}"))?;
        if output.status.success() {
            return Ok(normalize(&output.stdout));
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let code = output.status.code().unwrap_or(-1);
        anyhow::bail!("Windows OCR failed ({code}): {}", stderr.trim())
    }

    fn inline_powershell(script: &str) -> String {
        script
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("; ")
    }

    fn normalize(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes)
            .trim_start_matches('\u{feff}')
            .lines()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) fn recognize_winrt(path: &Path) -> anyhow::Result<String> {
    #[cfg(target_os = "windows")]
    {
        windows::recognize(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        anyhow::bail!("Windows OCR is only available on Windows");
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::process::Stdio;

    use super::*;

    #[test]
    fn winrt_timeout_kills_hung_subprocess_and_caps_output() {
        assert_eq!(WINRT_OCR_TIMEOUT, Duration::from_secs(15));
        assert_eq!(MAX_WINRT_OUTPUT_BYTES, 4 * 1024 * 1024);

        #[cfg(unix)]
        {
            let mut hung = Command::new("/bin/sleep");
            hung.arg("5")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let started = Instant::now();
            let err =
                output_with_timeout(&mut hung, Duration::from_millis(60), 1024, "Windows OCR")
                    .unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
            assert!(started.elapsed() < Duration::from_secs(2));
        }
    }
}
