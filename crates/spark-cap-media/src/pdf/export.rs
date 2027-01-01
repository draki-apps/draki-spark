//! Export PDF pages to PNG. At most 100 pages are written.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use tokio_util::sync::CancellationToken;

use super::args::arg;
use super::extract::detect_page_count;
use super::limits::{is_png, validate_pdf_file};
use super::process::{find_tool, missing_tool, raster_install_hint, run_tool};
use super::range::parse_page_range;

/// Renders `page_spec` into `dest_dir` as `page-001.png` style files.
pub async fn export_pdf_pages_png(
    pdf: &Path,
    page_spec: &str,
    dest_dir: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<usize> {
    validate_pdf_file(pdf)?;
    if dest_dir == pdf {
        anyhow::bail!("refusing to overwrite the input PDF");
    }
    let total = detect_page_count(pdf, cancel).await?;
    let spec = if page_spec.trim().is_empty() {
        "all"
    } else {
        page_spec.trim()
    };
    let pages = parse_page_range(spec, total).map_err(|_| {
        anyhow::anyhow!("Invalid page range for a {total}-page PDF. Use all, 1, 2-5, or 1,3-5")
    })?;
    if pages.is_empty() {
        anyhow::bail!("That PDF has no pages to export");
    }
    if dest_dir.exists() && !dest_dir.is_dir() {
        anyhow::bail!("output path is not a folder");
    }
    fs::create_dir_all(dest_dir).with_context(|| format!("create {}", dest_dir.display()))?;
    for page in &pages {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let png = dest_dir.join(format!("page-{page:03}.png"));
        if let Err(err) = rasterize_page(pdf, *page, &png, cancel).await {
            let _ = fs::remove_dir_all(dest_dir);
            return Err(err);
        }
    }
    Ok(pages.len())
}

pub(crate) async fn rasterize_page(
    pdf: &Path,
    page: u32,
    dest: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    if let Some(preview) =
        spark_core::preview_path_page_async(pdf.to_path_buf(), page, cancel.clone()).await
    {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if preview.kind == "pdf" {
            let image = PathBuf::from(&preview.image_path);
            if is_png(&image) && copy_file(&image, dest).is_ok() && is_png(dest) {
                return Ok(());
            }
        }
    }
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    let Some(program) = find_tool("pdftoppm") else {
        return Err(missing_tool(raster_install_hint()));
    };
    let prefix = dest.with_extension("");
    let page_no = page.to_string();
    let args = vec![
        arg("-png"),
        arg("-f"),
        arg(&page_no),
        arg("-l"),
        arg(&page_no),
        arg("-singlefile"),
        arg(pdf),
        arg(&prefix),
    ];
    run_tool(&program, &args, cancel).await?;
    if is_png(dest) {
        Ok(())
    } else {
        anyhow::bail!("pdftoppm did not write a PNG");
    }
}

fn copy_file(from: &Path, to: &Path) -> anyhow::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::copy(from, to).with_context(|| format!("copy {}", to.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn export_rejects_a_non_pdf_before_rendering() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, b"hello").unwrap();
        let err = export_pdf_pages_png(&notes, "1", dir.path(), &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not a PDF"));
    }
}
