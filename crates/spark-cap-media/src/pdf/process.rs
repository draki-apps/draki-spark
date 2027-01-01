//! Tool lookup and bounded argv execution.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use spark_plugin_sdk::util::{self, HostOs};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::sync::CancellationToken;

const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
pub(crate) const MAX_TOOL_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
const TOOL_HINT_PREFIX: &str = "tool-missing: ";

pub(crate) struct ProgramOutput {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

pub(crate) fn find_tool(name: &str) -> Option<PathBuf> {
    let absolute = [
        PathBuf::from(format!("/usr/bin/{name}")),
        PathBuf::from(format!("/opt/homebrew/bin/{name}")),
        PathBuf::from(format!("/usr/local/bin/{name}")),
    ];
    util::find_executable(&[name], &[], &absolute)
}

#[cfg(target_os = "macos")]
pub(crate) fn bundled_executable(name: &str) -> Option<PathBuf> {
    let bundled = PathBuf::from(format!("/usr/bin/{name}"));
    if util::is_executable(&bundled) {
        Some(bundled)
    } else {
        find_tool(name)
    }
}

pub(crate) async fn run_tool(
    program: &Path,
    args: &[OsString],
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    let result = run_argv(program, args, cancel).await?;
    if result.ok {
        Ok(())
    } else {
        Err(program_failure(&program_name(program), &result))
    }
}

pub(crate) async fn run_argv(
    program: &Path,
    args: &[OsString],
    cancel: &CancellationToken,
) -> anyhow::Result<ProgramOutput> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let mut command = tokio::process::Command::new(program);
    command
        .args(args)
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env_remove("GS_OPTIONS");
    let mut child = command
        .spawn()
        .with_context(|| format!("failed to run {}", program_name(program)))?;
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let collect = async {
        tokio::join!(
            read_capped_pipe(stdout_pipe, MAX_TOOL_OUTPUT_BYTES),
            read_capped_pipe(stderr_pipe, MAX_TOOL_OUTPUT_BYTES),
            child.wait(),
        )
    };
    let mut timeout = Box::pin(tokio::time::sleep(TOOL_TIMEOUT));
    let (stdout, stderr, status) = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            let _ = child.kill().await;
            anyhow::bail!("cancelled");
        }
        () = &mut timeout => {
            let _ = child.kill().await;
            anyhow::bail!("{} timed out", program_name(program));
        }
        done = collect => done,
    };
    let status = status.with_context(|| format!("{} failed", program_name(program)))?;
    let stdout = stdout.with_context(|| format!("{} stdout read failed", program_name(program)))?;
    let stderr = stderr.with_context(|| format!("{} stderr read failed", program_name(program)))?;
    Ok(ProgramOutput {
        ok: status.success(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

async fn read_capped_pipe<R: AsyncRead + Unpin>(
    pipe: Option<R>,
    max_bytes: usize,
) -> std::io::Result<Vec<u8>> {
    let Some(mut pipe) = pipe else {
        return Ok(Vec::new());
    };
    let mut buf = Vec::new();
    (&mut pipe)
        .take(max_bytes as u64)
        .read_to_end(&mut buf)
        .await?;
    if buf.len() >= max_bytes {
        let mut discard = [0u8; 8192];
        while pipe.read(&mut discard).await? > 0 {}
    }
    Ok(buf)
}

pub(crate) fn program_failure(program: &str, output: &ProgramOutput) -> anyhow::Error {
    let detail = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    if detail.is_empty() {
        anyhow::anyhow!("{program} failed")
    } else {
        anyhow::anyhow!("{program} failed: {}", util::truncate_chars(detail, 180))
    }
}

pub(crate) fn missing_tool(message: impl AsRef<str>) -> anyhow::Error {
    anyhow::anyhow!("{TOOL_HINT_PREFIX}{}", message.as_ref())
}

pub(crate) fn is_cancelled(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| cause.to_string() == "cancelled")
}

fn program_name(program: &Path) -> String {
    program
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| program.display().to_string())
}

pub(crate) fn merge_install_hint() -> String {
    match util::host_os() {
        HostOs::Macos => "No PDF merge tool found. Install poppler (`brew install poppler`) for pdfunite, or qpdf (`brew install qpdf`).".to_owned(),
        HostOs::Linux => "No PDF merge tool found. Install poppler-utils (`sudo apt install poppler-utils`) or qpdf (`sudo apt install qpdf`).".to_owned(),
        HostOs::Windows => "No PDF merge tool found. Install qpdf or Poppler for Windows and add qpdf or pdfunite to PATH.".to_owned(),
    }
}

pub(crate) fn text_install_hint() -> String {
    match util::host_os() {
        HostOs::Macos => "Could not extract PDF text. Install poppler (`brew install poppler`) so pdftotext is on PATH.".to_owned(),
        HostOs::Linux => "Could not extract PDF text. Install poppler-utils (`sudo apt install poppler-utils`) or mupdf-tools (`sudo apt install mupdf-tools`).".to_owned(),
        HostOs::Windows => "Could not extract PDF text. Install Poppler for Windows (pdftotext) or MuPDF (mutool) and add it to PATH.".to_owned(),
    }
}

pub(crate) fn raster_install_hint() -> String {
    match util::host_os() {
        HostOs::Macos => "Could not render PDF pages. Install poppler (`brew install poppler`) so pdftoppm is on PATH.".to_owned(),
        HostOs::Linux => "Could not render PDF pages. Install poppler-utils (`sudo apt install poppler-utils`).".to_owned(),
        HostOs::Windows => "Could not render PDF pages. Install Poppler for Windows and add pdftoppm to PATH.".to_owned(),
    }
}

pub(crate) fn page_count_hint() -> String {
    match util::host_os() {
        HostOs::Macos => "Could not read the PDF page count.".to_owned(),
        HostOs::Linux => "Could not read the PDF page count. Install poppler-utils (`sudo apt install poppler-utils`) or qpdf.".to_owned(),
        HostOs::Windows => "Could not read the PDF page count. Install qpdf or Poppler (pdfinfo) and add it to PATH.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_capped_pipe_bounds_memory_and_drains_remainder() {
        let oversized = vec![b'X'; 40_960];
        let cursor = std::io::Cursor::new(oversized);
        let capped = read_capped_pipe(Some(cursor), 1024).await.unwrap();
        assert_eq!(capped.len(), 1024);
        assert!(capped.iter().all(|byte| *byte == b'X'));
        assert_eq!(MAX_TOOL_OUTPUT_BYTES, 4 * 1024 * 1024);
    }
}
