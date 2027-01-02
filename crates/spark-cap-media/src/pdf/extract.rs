//! Text extraction with an OCR fallback for scans.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::args::{
    mutool_info_args, mutool_text_args, pdfinfo_args, pdftotext_args, qpdf_count_args,
};
use super::export::rasterize_page;
use super::limits::validate_pdf_file;
use super::process::{
    find_tool, is_cancelled, missing_tool, page_count_hint, program_failure, run_argv,
    text_install_hint,
};

const MAX_OCR_PAGES: u32 = 20;
const MIN_EXTRACTED_CHARS: usize = 20;

/// Extracts text, using on-device OCR when the embedded text is too short.
pub async fn extract_pdf_text(path: &Path, cancel: &CancellationToken) -> anyhow::Result<String> {
    let extracted = extract_document(path, cancel).await?;
    Ok(extracted.text)
}

struct Extraction {
    text: String,
}

async fn extract_document(path: &Path, cancel: &CancellationToken) -> anyhow::Result<Extraction> {
    validate_pdf_file(path)?;
    let mut text = String::new();
    let mut page_count = 0u32;
    let mut found = false;

    #[cfg(target_os = "macos")]
    {
        match super::pdfkit::pdfkit_extract(path, cancel).await {
            Ok((count, value)) if count > 0 || !value.trim().is_empty() => {
                page_count = count;
                text = value;
                found = true;
            }
            Err(err) if is_cancelled(&err) => return Err(err),
            _ => {}
        }
    }

    if !found {
        match external_text(path, cancel).await {
            Ok(Some(value)) => {
                text = value;
                found = true;
            }
            Ok(None) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }

    if page_count == 0 {
        match detect_page_count(path, cancel).await {
            Ok(count) => page_count = count,
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }

    if !found && page_count == 0 {
        return Err(missing_tool(text_install_hint()));
    }

    if needs_ocr(&text, page_count) {
        match ocr_pdf(path, page_count, cancel).await {
            Ok(ocr) if extracted_char_count(&ocr) > 0 => text = ocr,
            Ok(_) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => {}
        }
    }
    Ok(Extraction { text })
}

async fn external_text(path: &Path, cancel: &CancellationToken) -> anyhow::Result<Option<String>> {
    if let Some(program) = find_tool("pdftotext") {
        let result = run_argv(&program, &pdftotext_args(path), cancel).await?;
        if result.ok {
            return Ok(Some(result.stdout));
        }
    }
    if let Some(program) = find_tool("mutool") {
        let result = run_argv(&program, &mutool_text_args(path), cancel).await?;
        if result.ok {
            return Ok(Some(result.stdout));
        }
    }
    Ok(None)
}

pub(crate) async fn detect_page_count(
    path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<u32> {
    let mut failure: Option<anyhow::Error> = None;
    #[cfg(target_os = "macos")]
    {
        match super::pdfkit::pdfkit_page_count(path, cancel).await {
            Ok(count) if count > 0 => return Ok(count),
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(err) => failure = Some(err),
            _ => {}
        }
    }
    for (name, args, bare) in [
        ("pdfinfo", pdfinfo_args(path), false),
        ("qpdf", qpdf_count_args(path), true),
        ("mutool", mutool_info_args(path), false),
    ] {
        match count_with_tool(name, &args, bare, cancel).await {
            Ok(Some(count)) => return Ok(count),
            Ok(None) => {}
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(err) => failure = Some(err),
        }
    }
    if let Some(count) = preview_page_count(path, cancel).await {
        return Ok(count);
    }
    if let Some(err) = failure {
        return Err(err);
    }
    Err(missing_tool(page_count_hint()))
}

async fn count_with_tool(
    name: &str,
    args: &[std::ffi::OsString],
    bare: bool,
    cancel: &CancellationToken,
) -> anyhow::Result<Option<u32>> {
    let Some(program) = find_tool(name) else {
        return Ok(None);
    };
    let result = run_argv(&program, args, cancel).await?;
    if !result.ok {
        return Err(program_failure(name, &result));
    }
    let count = if bare {
        result.stdout.trim().parse().ok()
    } else {
        parse_page_count_line(&result.stdout)
    };
    Ok(count.filter(|value| *value > 0))
}

fn parse_page_count_line(stdout: &str) -> Option<u32> {
    for line in stdout.lines() {
        let line = line.trim();
        let rest = line
            .strip_prefix("Pages:")
            .or_else(|| line.strip_prefix("pages:"))?;
        if let Ok(count) = rest.trim().parse::<u32>() {
            return Some(count);
        }
    }
    None
}

async fn preview_page_count(path: &Path, cancel: &CancellationToken) -> Option<u32> {
    let preview =
        spark_core::preview_path_page_async(path.to_path_buf(), 1, cancel.clone()).await?;
    if cancel.is_cancelled() {
        return None;
    }
    (preview.kind == "pdf" && preview.page_count > 0).then_some(preview.page_count)
}

fn needs_ocr(text: &str, page_count: u32) -> bool {
    page_count >= 1 && extracted_char_count(text) < MIN_EXTRACTED_CHARS
}

fn extracted_char_count(text: &str) -> usize {
    text.chars().filter(|ch| !ch.is_whitespace()).count()
}

async fn ocr_pdf(
    path: &Path,
    page_count: u32,
    cancel: &CancellationToken,
) -> anyhow::Result<String> {
    let limit = page_count.min(MAX_OCR_PAGES);
    if limit == 0 {
        return Ok(String::new());
    }
    let scratch = ScratchDir::create()?;
    let mut blocks = Vec::new();
    for page in 1..=limit {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let png = scratch.path.join(format!("page-{page:03}.png"));
        if rasterize_page(path, page, &png, cancel).await.is_err() {
            let _ = fs::remove_file(&png);
            continue;
        }
        let recognized = spark_core::ocr::recognize_text_async(png.clone(), cancel.clone()).await;
        let _ = fs::remove_file(&png);
        let recognized = match recognized {
            Ok(value) => value,
            Err(err) if is_cancelled(&err) => return Err(err),
            Err(_) => continue,
        };
        let recognized = recognized.trim();
        if recognized.is_empty() {
            continue;
        }
        blocks.push(format!("--- Page {page} ---\n{recognized}"));
    }
    Ok(blocks.join("\n\n"))
}

struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn create() -> anyhow::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("spark-pdf-{}-{seq}-{nanos}", std::process::id()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder
                .create(&path)
                .with_context(|| format!("create {}", path.display()))?;
        }
        #[cfg(not(unix))]
        {
            fs::create_dir(&path).with_context(|| format!("create {}", path.display()))?;
        }
        Ok(Self { path })
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn extract_rejects_non_pdf_before_tools() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, b"hello").unwrap();
        let err = extract_pdf_text(&notes, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not a PDF"));
    }

    #[test]
    fn page_count_line_parser_is_strict() {
        assert_eq!(parse_page_count_line("Pages: 12\n").unwrap(), 12);
        assert!(parse_page_count_line("Title: nope").is_none());
    }
}
