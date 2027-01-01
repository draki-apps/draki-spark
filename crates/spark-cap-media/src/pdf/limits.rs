//! Hard caps for PDF inputs.

use std::fs;
use std::io::Read;
use std::path::Path;

pub const MAX_PDF_INPUT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_EXPORT_PAGES: u32 = 100;
pub const MAX_MERGE_FILES: usize = 64;

pub(crate) fn validate_pdf_file(path: &Path) -> anyhow::Result<()> {
    if !is_pdf_path(path) {
        anyhow::bail!("{} is not a PDF", display_name(path));
    }
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => anyhow::bail!("{} is not a file", display_name(path)),
        Ok(meta) if meta.len() > MAX_PDF_INPUT_BYTES => {
            anyhow::bail!("{} is larger than 256 MiB", display_name(path))
        }
        Ok(_) => Ok(()),
        Err(err) => anyhow::bail!("Cannot read {}: {err}", path.display()),
    }
}

pub(crate) fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

pub(crate) fn has_pdf_header(path: &Path) -> bool {
    read_prefix(path, 1_024).is_some_and(|bytes| bytes.windows(5).any(|window| window == b"%PDF-"))
}

pub(crate) fn is_png(path: &Path) -> bool {
    read_prefix(path, 8).is_some_and(|bytes| bytes == b"\x89PNG\r\n\x1a\n")
}

fn read_prefix(path: &Path, limit: usize) -> Option<Vec<u8>> {
    let mut file = fs::File::open(path).ok()?;
    let mut buffer = vec![0_u8; limit];
    let read = Read::read(&mut file, &mut buffer).ok()?;
    buffer.truncate(read);
    Some(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_match_the_host_limits() {
        assert_eq!(MAX_PDF_INPUT_BYTES, 256 * 1024 * 1024);
        assert_eq!(MAX_EXPORT_PAGES, 100);
        assert_eq!(MAX_MERGE_FILES, 64);
    }

    #[test]
    fn oversize_and_non_pdf_files_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, b"hello").unwrap();
        assert!(
            validate_pdf_file(&text)
                .unwrap_err()
                .to_string()
                .contains("not a PDF")
        );

        let huge = dir.path().join("huge.pdf");
        let file = std::fs::File::create(&huge).unwrap();
        file.set_len(MAX_PDF_INPUT_BYTES + 1).unwrap();
        let err = validate_pdf_file(&huge).unwrap_err().to_string();
        assert!(err.contains("256 MiB"));

        let missing = dir.path().join("missing.pdf");
        assert!(validate_pdf_file(&missing).is_err());
    }
}
