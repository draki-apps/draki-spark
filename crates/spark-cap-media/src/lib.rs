//! Host capabilities for OCR, the screen eyedropper, and PDF tools.
//!
//! External programs are spawned with argv only. User text is never interpolated
//! into a shell command.

pub mod eyedropper;
pub mod ocr;
pub mod pdf;

pub use eyedropper::pick_screen_color;
pub use ocr::{
    OcrProvider, OcrProviderMeta, OcrRegistry, capture_screen_region_png, ocr_backend_available,
    png_dimensions, read_clipboard_png,
};
pub use pdf::{
    MAX_EXPORT_PAGES, MAX_MERGE_FILES, MAX_PDF_INPUT_BYTES, PageRangeError, export_pdf_pages_png,
    extract_pdf_text, merge_pdfs, parse_page_range,
};
