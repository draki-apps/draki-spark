//! Merge PDFs with the first available host tool.

use std::fs;
use std::path::{Path, PathBuf};

use tokio_util::sync::CancellationToken;

#[cfg(target_os = "macos")]
use super::args::join_args;
use super::args::{gs_args, path_has_percent, pdfunite_args, qpdf_args};
use super::limits::{MAX_MERGE_FILES, has_pdf_header, validate_pdf_file};
use super::process::{find_tool, is_cancelled, merge_install_hint, missing_tool, run_tool};

#[cfg(target_os = "macos")]
use super::pdfkit::{self, osascript_program};
#[cfg(target_os = "macos")]
use spark_plugin_sdk::util::is_executable;

enum Merger {
    #[cfg(target_os = "macos")]
    Join(PathBuf),
    #[cfg(target_os = "macos")]
    PdfKit,
    PdfUnite(PathBuf),
    Qpdf(PathBuf),
    Ghostscript(PathBuf),
}

/// Merges `inputs` into `output`. Refuses too many files, oversize inputs, and shell-looking tools.
pub async fn merge_pdfs(
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    if inputs.len() < 2 {
        anyhow::bail!("Select at least 2 PDFs to merge");
    }
    if inputs.len() > MAX_MERGE_FILES {
        anyhow::bail!("Select at most {MAX_MERGE_FILES} PDFs");
    }
    for path in inputs {
        validate_pdf_file(path)?;
    }
    if inputs.iter().any(|input| input == output) {
        anyhow::bail!("refusing to overwrite an input PDF");
    }
    let mergers = available_mergers();
    if mergers.is_empty() {
        return Err(missing_tool(merge_install_hint()));
    }
    let mut failure: Option<anyhow::Error> = None;
    for merger in mergers {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match dispatch_merge(&merger, inputs, output, cancel).await {
            Ok(()) if has_pdf_header(output) => return Ok(()),
            Ok(()) => {
                discard_output(output, inputs);
                failure = Some(anyhow::anyhow!("merge tool did not write a PDF"));
            }
            Err(err) if is_cancelled(&err) => {
                discard_output(output, inputs);
                return Err(err);
            }
            Err(err) => {
                discard_output(output, inputs);
                failure = Some(err);
            }
        }
    }
    Err(failure.unwrap_or_else(|| missing_tool(merge_install_hint())))
}

fn available_mergers() -> Vec<Merger> {
    let mut mergers = Vec::new();
    #[cfg(target_os = "macos")]
    {
        let join =
            PathBuf::from("/System/Library/Automator/Combine PDF Pages.action/Contents/MacOS/join");
        if is_executable(&join) {
            mergers.push(Merger::Join(join));
        }
        if osascript_program().is_some() {
            mergers.push(Merger::PdfKit);
        }
    }
    if let Some(program) = find_tool("pdfunite") {
        mergers.push(Merger::PdfUnite(program));
    }
    if let Some(program) = find_tool("qpdf") {
        mergers.push(Merger::Qpdf(program));
    }
    if let Some(program) = find_tool("gs") {
        mergers.push(Merger::Ghostscript(program));
    }
    mergers
}

async fn dispatch_merge(
    merger: &Merger,
    inputs: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<()> {
    match merger {
        #[cfg(target_os = "macos")]
        Merger::Join(program) => run_tool(program, &join_args(inputs, output), cancel).await,
        #[cfg(target_os = "macos")]
        Merger::PdfKit => pdfkit::pdfkit_merge(inputs, output, cancel).await,
        Merger::PdfUnite(program) => {
            run_tool(program, &pdfunite_args(inputs, output), cancel).await
        }
        Merger::Qpdf(program) => run_tool(program, &qpdf_args(inputs, output), cancel).await,
        Merger::Ghostscript(program) => {
            if path_has_percent(output) {
                anyhow::bail!("ghostscript cannot use an output path that contains %");
            }
            run_tool(program, &gs_args(inputs, output), cancel).await
        }
    }
}

fn discard_output(path: &Path, inputs: &[PathBuf]) {
    if inputs.iter().any(|input| input == path) {
        return;
    }
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn merge_rejects_unsafe_counts_before_any_tool() {
        let cancel = CancellationToken::new();
        let one = vec![PathBuf::from("/tmp/only-one.pdf")];
        let err = merge_pdfs(&one, Path::new("/tmp/out.pdf"), &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("at least 2"));

        let too_many: Vec<_> = (0..65)
            .map(|index| PathBuf::from(format!("/tmp/n{index}.pdf")))
            .collect();
        let err = merge_pdfs(&too_many, Path::new("/tmp/out.pdf"), &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("64"));
    }

    #[tokio::test]
    async fn merge_rejects_oversize_inputs() {
        let dir = tempfile::tempdir().unwrap();
        let huge = dir.path().join("huge.pdf");
        let other = dir.path().join("other.pdf");
        std::fs::File::create(&huge)
            .unwrap()
            .set_len(crate::pdf::limits::MAX_PDF_INPUT_BYTES + 1)
            .unwrap();
        std::fs::write(&other, b"%PDF-1.4\n").unwrap();
        let err = merge_pdfs(
            &[huge, other],
            &dir.path().join("out.pdf"),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("256 MiB"));
    }
}
