//! Tool lookup and bounded argv execution.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use spark_plugin_sdk::util::{self, HostOs};
use tokio_util::sync::CancellationToken;

const TOOL_TIMEOUT: Duration = Duration::from_secs(120);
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
    let child = command
        .spawn()
        .with_context(|| format!("failed to run {}", program_name(program)))?;
    let mut wait = Box::pin(child.wait_with_output());
    let mut timeout = Box::pin(tokio::time::sleep(TOOL_TIMEOUT));
    let finished = tokio::select! {
        biased;
        _ = cancel.cancelled() => {
            anyhow::bail!("cancelled");
        }
        () = &mut timeout => {
            anyhow::bail!("{} timed out", program_name(program));
        }
        result = &mut wait => result,
    };
    let output = finished.with_context(|| format!("{} failed", program_name(program)))?;
    Ok(ProgramOutput {
        ok: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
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
