#![allow(unused_imports)]
use std::ffi::OsStr;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::command_util;
use super::guard::{
    MAX_OCR_IMAGE_BYTES, MAX_OCR_STDERR_BYTES, MAX_OCR_STDOUT_BYTES, is_special_file_type,
    validate_clipboard_png_bytes,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CLIPBOARD_SCRIPT: &str = r"
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $img = [System.Windows.Forms.Clipboard]::GetImage()
    if ($null -eq $img) { exit 2 }
    $out = $env:SPARK_CLIP_PNG
    if ([string]::IsNullOrWhiteSpace($out)) { exit 3 }
    $img.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
    $img.Dispose()
    exit 0
";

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

const CAPTURE_SCRIPT: &str = r"
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -AssemblyName System.Drawing
    $quote = [char]34
    $signature = '[DllImport(' + $quote + 'user32.dll' + $quote + ')] public static extern uint GetClipboardSequenceNumber();'
    Add-Type -TypeDefinition ('using System; using System.Runtime.InteropServices; public static class SparkClipSeq { ' + $signature + ' }')
    $out = $env:SPARK_CAPTURE_PNG
    if ([string]::IsNullOrWhiteSpace($out)) { exit 3 }
    $start = [SparkClipSeq]::GetClipboardSequenceNumber()
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while ([DateTime]::UtcNow -lt $deadline) {
        Start-Sleep -Milliseconds 200
        $now = [SparkClipSeq]::GetClipboardSequenceNumber()
        if ($now -eq $start) { continue }
        $img = [System.Windows.Forms.Clipboard]::GetImage()
        if ($null -eq $img) { continue }
        $img.Save($out, [System.Drawing.Imaging.ImageFormat]::Png)
        $img.Dispose()
        exit 0
    }
    exit 4
";

const PROBE_SCRIPT: &str = r"
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName System.Runtime.WindowsRuntime | Out-Null
    $null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType = WindowsRuntime]
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $engine) { exit 3 }
    exit 0
";

struct RemoveFile(PathBuf);

impl Drop for RemoveFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    let path = super::unique_png("spark-clip").ok()?;
    let _remove = RemoveFile(path.clone());
    let output = powershell(
        CLIPBOARD_SCRIPT,
        &[("SPARK_CLIP_PNG", path.as_os_str())],
        Duration::from_secs(2),
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink()
        || is_special_file_type(&meta.file_type())
        || !meta.is_file()
        || meta.len() == 0
        || meta.len() > MAX_OCR_IMAGE_BYTES
    {
        return None;
    }
    let file = std::fs::File::open(&path).ok()?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_OCR_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    validate_clipboard_png_bytes(bytes)
}

pub(crate) fn recognize(path: &Path) -> anyhow::Result<String> {
    match recognize_winrt(path) {
        WinRtOcr::Text(text) => Ok(text),
        WinRtOcr::Unavailable => match command_util::recognize_tesseract(path)? {
            Some(text) => Ok(text),
            None => Ok(String::new()),
        },
        WinRtOcr::Failed(err) => match command_util::recognize_tesseract(path) {
            Ok(Some(text)) => Ok(text),
            Ok(None) => Err(err),
            Err(tesseract) => Err(anyhow::anyhow!("{err}; {tesseract}")),
        },
    }
}

pub(crate) fn ocr_backend_available() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    if command_util::command_on_path("tesseract") {
        return true;
    }
    *CACHED.get_or_init(probe_winrt_ocr)
}

pub(super) async fn capture(
    out_path: PathBuf,
    cancel: CancellationToken,
) -> anyhow::Result<Option<PathBuf>> {
    if cancel.is_cancelled() {
        return Ok(None);
    }
    let inline = inline_powershell(CAPTURE_SCRIPT);
    debug_assert!(
        !inline.contains('"'),
        "powershell script must not contain double quotes"
    );
    let mut waiter = tokio::process::Command::new(powershell_binary());
    waiter
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command"])
        .arg(&inline)
        .env("SPARK_CAPTURE_PNG", &out_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(CREATE_NO_WINDOW);
    let mut waiter = waiter
        .spawn()
        .context("failed to watch the clipboard for a screen clip")?;
    let mut explorer = match tokio::process::Command::new("explorer.exe")
        .arg("ms-screenclip:")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            let _ = waiter.start_kill();
            let _ = waiter.wait().await;
            let _ = std::fs::remove_file(&out_path);
            return Err(err).context("failed to launch screen clip");
        }
    };
    drop(tokio::spawn(async move {
        let _ = explorer.wait().await;
    }));
    let status = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = waiter.start_kill();
            let _ = waiter.wait().await;
            let _ = std::fs::remove_file(&out_path);
            return Ok(None);
        }
        _ = tokio::time::sleep(Duration::from_secs(21)) => {
            let _ = waiter.start_kill();
            let _ = waiter.wait().await;
            let _ = std::fs::remove_file(&out_path);
            return Ok(None);
        }
        status = waiter.wait() => status.context("failed to wait for screen clip")?,
    };
    if status.code() == Some(0) && super::captured_png(&out_path) {
        return Ok(Some(out_path));
    }
    let _ = std::fs::remove_file(&out_path);
    if status.code() == Some(4) || status.code().is_none() {
        return Ok(None);
    }
    anyhow::bail!("screen clip capture failed with status {status}")
}

enum WinRtOcr {
    Text(String),
    Unavailable,
    Failed(anyhow::Error),
}

fn recognize_winrt(path: &Path) -> WinRtOcr {
    let output = match powershell(
        OCR_SCRIPT,
        &[("SPARK_OCR_IMAGE_PATH", path.as_os_str())],
        Duration::from_secs(25),
    ) {
        Ok(output) => output,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return WinRtOcr::Unavailable,
        Err(err) => return WinRtOcr::Failed(anyhow::anyhow!("Windows OCR failed: {err}")),
    };
    if output.status.success() {
        return WinRtOcr::Text(command_util::normalize_ocr_text(&output.stdout));
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr} {stdout}");
    if winrt_unavailable(output.status.code(), &combined) {
        return WinRtOcr::Unavailable;
    }
    let detail = stderr.trim();
    let code = output.status.code().unwrap_or(-1);
    WinRtOcr::Failed(anyhow::anyhow!("Windows OCR failed ({code}): {detail}"))
}

fn winrt_unavailable(code: Option<i32>, text: &str) -> bool {
    if matches!(code, Some(3 | 4)) {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    lower.contains("unable to find type")
        || lower.contains("cannot find type")
        || lower.contains("class not registered")
        || lower.contains("0x80040154")
}

fn probe_winrt_ocr() -> bool {
    powershell(PROBE_SCRIPT, &[], Duration::from_secs(5))
        .ok()
        .is_some_and(|output| output.status.success())
}

fn powershell_binary() -> &'static str {
    static BIN: OnceLock<&'static str> = OnceLock::new();
    BIN.get_or_init(|| {
        if command_util::command_on_path("powershell") {
            "powershell"
        } else if command_util::command_on_path("pwsh") {
            "pwsh"
        } else {
            "powershell"
        }
    })
}

fn powershell(
    script: &str,
    env: &[(&str, &OsStr)],
    timeout: Duration,
) -> std::io::Result<command_util::BoundedOutput> {
    let inline = inline_powershell(script);
    debug_assert!(
        !inline.contains('"'),
        "powershell script must not contain double quotes"
    );
    let mut command = std::process::Command::new(powershell_binary());
    command
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command"])
        .arg(&inline)
        .stdin(Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    command.creation_flags(CREATE_NO_WINDOW);
    command_util::output_with_timeout_bounded(
        &mut command,
        timeout,
        MAX_OCR_STDOUT_BYTES,
        MAX_OCR_STDERR_BYTES,
    )
}

fn inline_powershell(script: &str) -> String {
    script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}
