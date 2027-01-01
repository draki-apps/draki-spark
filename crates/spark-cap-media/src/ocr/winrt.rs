//! Windows.Media.Ocr via PowerShell. The image path is an environment variable, not script text.

use std::path::Path;

#[cfg(target_os = "windows")]
mod windows {
    use std::path::Path;
    use std::process::{Command, Stdio};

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
        let output = command
            .output()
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
