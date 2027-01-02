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
    let created_dir = !dest_dir.exists();
    fs::create_dir_all(dest_dir).with_context(|| format!("create {}", dest_dir.display()))?;
    let mut cleanup = ExportCleanup::new(dest_dir.to_path_buf(), created_dir);
    for page in &pages {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let png = dest_dir.join(format!("page-{page:03}.png"));
        cleanup.track(png.clone());
        rasterize_page(pdf, *page, &png, cancel).await?;
    }
    cleanup.disarm();
    Ok(pages.len())
}

struct ExportCleanup {
    dest_dir: PathBuf,
    created_dir: bool,
    written: Vec<PathBuf>,
    armed: bool,
}

impl ExportCleanup {
    fn new(dest_dir: PathBuf, created_dir: bool) -> Self {
        Self {
            dest_dir,
            created_dir,
            written: Vec::new(),
            armed: true,
        }
    }

    fn track(&mut self, path: PathBuf) {
        self.written.push(path);
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for ExportCleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        for file in &self.written {
            let _ = fs::remove_file(file);
        }
        if self.created_dir {
            let _ = fs::remove_dir(&self.dest_dir);
        }
    }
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
    async fn export_rejects_a_non_pdf_and_refuses_overwriting_input_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.txt");
        std::fs::write(&notes, b"hello").unwrap();
        let err = export_pdf_pages_png(&notes, "1", dir.path(), &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not a PDF"), "{err}");

        let pdf = dir.path().join("doc.pdf");
        std::fs::write(&pdf, b"%PDF-1.4\n%%EOF\n").unwrap();
        let overwrite_err = export_pdf_pages_png(&pdf, "1", &pdf, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            overwrite_err.to_string().contains("refusing to overwrite"),
            "{overwrite_err}"
        );
    }

    #[test]
    fn export_cleanup_removes_partial_pngs_when_armed_and_preserves_outputs_when_disarmed() {
        let dir = tempfile::tempdir().unwrap();
        let existing_file = dir.path().join("keep-me.txt");
        let partial_png = dir.path().join("page-001.png");
        std::fs::write(&existing_file, b"user data").unwrap();
        std::fs::write(&partial_png, b"partial").unwrap();

        {
            let mut guard = ExportCleanup::new(dir.path().to_path_buf(), false);
            guard.track(partial_png.clone());
        }
        assert!(!partial_png.exists(), "partial PNG must be cleaned up");
        assert!(
            existing_file.exists(),
            "pre-existing user file must survive"
        );

        let fresh_dir = dir.path().join("fresh-export");
        std::fs::create_dir(&fresh_dir).unwrap();
        let fresh_png = fresh_dir.join("page-001.png");
        std::fs::write(&fresh_png, b"partial").unwrap();
        {
            let mut guard = ExportCleanup::new(fresh_dir.clone(), true);
            guard.track(fresh_png);
        }
        assert!(
            !fresh_dir.exists(),
            "newly created empty export dir removed"
        );

        let completed_dir = dir.path().join("completed-export");
        std::fs::create_dir(&completed_dir).unwrap();
        let completed_png = completed_dir.join("page-001.png");
        std::fs::write(&completed_png, b"\x89PNG\r\n\x1a\nok").unwrap();
        {
            let mut guard = ExportCleanup::new(completed_dir.clone(), true);
            guard.track(completed_png.clone());
            guard.disarm();
        }
        assert!(completed_dir.is_dir(), "disarmed export dir must survive");
        assert!(
            completed_png.is_file(),
            "disarmed exported PNG must survive"
        );
    }
}
