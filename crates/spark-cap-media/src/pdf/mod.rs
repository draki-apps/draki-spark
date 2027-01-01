//! PDF merge, text extraction, and PNG export.
//!
//! Paths are argv elements. JavaScript source never contains a path.

mod args;
mod export;
mod extract;
mod limits;
mod merge;
mod process;
mod range;

#[cfg(target_os = "macos")]
mod pdfkit;

pub use export::export_pdf_pages_png;
pub use extract::extract_pdf_text;
pub use limits::{MAX_EXPORT_PAGES, MAX_MERGE_FILES, MAX_PDF_INPUT_BYTES};
pub use merge::merge_pdfs;
pub use range::{PageRangeError, parse_page_range};
