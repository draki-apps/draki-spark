use std::collections::HashMap;

use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::pages::{MAX_EXPORT_PAGES, PageRangeError, parse_page_range};

struct PdfHost {
    os: String,
    selected: Vec<String>,
    files: HashMap<String, u64>,
    pdf_text: String,
    ocr: Result<String, String>,
    ops: std::sync::Mutex<Vec<String>>,
    written: std::sync::Mutex<Vec<(String, String)>>,
}

impl PdfHost {
    fn new(selected: Vec<&str>, files: Vec<(&str, u64)>) -> Self {
        Self {
            os: "macos".into(),
            selected: selected.into_iter().map(str::to_owned).collect(),
            files: files
                .into_iter()
                .map(|(path, size)| (path.to_owned(), size))
                .collect(),
            pdf_text: String::new(),
            ocr: Ok(String::new()),
            ops: std::sync::Mutex::new(Vec::new()),
            written: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl HostApi for PdfHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: self.os.clone(),
            active_dir: Some("/docs".into()),
            selected_files: self.selected.clone(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: None,
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        Ok(match self.files.get(path) {
            Some(size) => FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: *size,
                modified_ms: 0,
            },
            None => FsStat {
                exists: false,
                is_dir: false,
                is_file: false,
                size: 0,
                modified_ms: 0,
            },
        })
    }

    fn pdf_op(&self, op: &str, args_json: &str) -> Result<String, String> {
        self.ops.lock().unwrap().push(format!("{op}:{args_json}"));
        if op == "extract-text" {
            Ok(self.pdf_text.clone())
        } else {
            Ok("2".into())
        }
    }

    fn ocr_recognize(&self, _image_path: &str) -> Result<String, String> {
        self.ocr.clone()
    }

    fn fs_write_bytes(&self, path: &str, data: &[u8], _owner_only: bool) -> Result<(), String> {
        self.written
            .lock()
            .unwrap()
            .push((path.to_owned(), String::from_utf8_lossy(data).into_owned()));
        Ok(())
    }
}

#[test]
fn page_ranges_expand_and_cap() {
    assert_eq!(parse_page_range("1-3,5", 10).unwrap(), vec![1, 2, 3, 5]);
    assert_eq!(
        parse_page_range(" 1 - 3 , 5 ", 10).unwrap(),
        vec![1, 2, 3, 5]
    );
    assert_eq!(parse_page_range("all", 3).unwrap(), vec![1, 2, 3]);
    assert!(parse_page_range("all", 0).unwrap().is_empty());
    assert!(parse_page_range("", 4).is_err());
    assert!(parse_page_range("0", 4).is_err());
    assert!(parse_page_range("3-1", 4).is_err());
    assert_eq!(
        parse_page_range("1-1000", 1000).unwrap().len(),
        MAX_EXPORT_PAGES as usize
    );
    assert_eq!(page_error(), PageRangeError);
}

fn page_error() -> PageRangeError {
    parse_page_range("nope", 3).unwrap_err()
}

#[test]
fn oversized_pdf_is_refused_before_pdf_op_and_redacts_directory_path() {
    let host = PdfHost::new(
        vec!["/private/vault/a.pdf", "/private/vault/b.pdf"],
        vec![
            ("/private/vault/a.pdf", 256 * 1024 * 1024 + 1),
            ("/private/vault/b.pdf", 10),
        ],
    );
    let err = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "pdf".into(),
            trigger: Some("pdf".into()),
            terms: "1-3,5".into(),
            limit: 8,
        },
    )
    .unwrap_err();
    assert!(err.contains("256 MiB"), "{err}");
    assert!(!err.contains("/private/vault/"), "leaked directory: {err}");
    assert!(host.ops.lock().unwrap().is_empty());
}

#[test]
fn sparse_extract_falls_back_to_ocr_and_preserves_short_text_if_ocr_unavailable() {
    let mut host = PdfHost::new(
        vec!["/docs/a.pdf", "/docs/b.pdf"],
        vec![("/docs/a.pdf", 20), ("/docs/b.pdf", 20)],
    );
    host.pdf_text = "   ".into();
    host.ocr = Ok("recognized page".into());

    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "pdf".into(),
            trigger: Some("pdf".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    let extract = items
        .iter()
        .find(|item| item.primary_action.id == "extract-text")
        .unwrap();
    let outcome =
        super::guest::execute_with(&host, "extract-text", &extract.primary_action.target).unwrap();
    assert!(outcome.toast.unwrap().contains("Wrote a.txt"));
    assert_eq!(host.written.lock().unwrap()[0].1, "recognized page");

    // When PDF has short valid text ("Invoice #42") and OCR fails, keep extracted text!
    let mut short_host = PdfHost::new(vec!["/docs/a.pdf"], vec![("/docs/a.pdf", 20)]);
    short_host.pdf_text = "Invoice #42".into();
    short_host.ocr = Err("ocr unavailable".into());
    let outcome =
        super::guest::execute_with(&short_host, "extract-text", &extract.primary_action.target)
            .unwrap();
    assert!(outcome.toast.unwrap().contains("Wrote a.txt"));
    assert_eq!(short_host.written.lock().unwrap()[0].1, "Invoice #42");
}

#[test]
fn windows_backslash_paths_empty_selection_and_global_query_guard() {
    // Windows backslash paths produce clean Windows destinations and non-clobber names.
    let mut win_host = PdfHost::new(
        vec!["C:\\Docs\\report.pdf", "C:\\Docs\\appendix.pdf"],
        vec![
            ("C:\\Docs\\report.pdf", 120),
            ("C:\\Docs\\appendix.pdf", 80),
            ("C:\\Docs\\Merged.pdf", 99),
            ("C:\\Docs\\report.txt", 10),
        ],
    );
    win_host.os = "windows".into();

    let items = super::guest::query_with(
        &win_host,
        &QueryInput {
            raw_query: "pdf 2-4".into(),
            trigger: Some("pdf".into()),
            terms: "2-4".into(),
            limit: 8,
        },
    )
    .unwrap();
    // Explicit page range boosts Export Pages to top!
    assert_eq!(items[0].primary_action.id, "export-png");
    assert_eq!(items[0].path.as_deref(), Some("C:\\Docs\\report_pages"));

    let merge = items
        .iter()
        .find(|item| item.primary_action.id == "merge")
        .unwrap();
    assert_eq!(merge.path.as_deref(), Some("C:\\Docs\\Merged (2).pdf"));
    let merge_out =
        super::guest::execute_with(&win_host, "merge", &merge.primary_action.target).unwrap();
    assert_eq!(
        merge_out.toast.as_deref(),
        Some("Merged into Merged (2).pdf")
    );

    let extract = items
        .iter()
        .find(|item| item.primary_action.id == "extract-text")
        .unwrap();
    assert_eq!(extract.path.as_deref(), Some("C:\\Docs\\report (2).txt"));

    // Untriggered calculator expression `20-10` with PDFs selected must NOT hijack or tracing::error!
    let calc = super::guest::query_with(
        &win_host,
        &QueryInput {
            raw_query: "20-10".into(),
            trigger: None,
            terms: "20-10".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert!(calc.is_empty());

    // Triggered `pdf` with no PDFs selected shows actionable guidance instead of empty list.
    let empty_host = PdfHost::new(Vec::new(), Vec::new());
    let hint = super::guest::query_with(
        &empty_host,
        &QueryInput {
            raw_query: "pdf".into(),
            trigger: Some("pdf".into()),
            terms: "".into(),
            limit: 8,
        },
    )
    .unwrap();
    assert_eq!(hint.len(), 1);
    assert_eq!(hint[0].id, "pdf-tools:hint:select");

    // Unsafe traversal output path in execute payload is rejected.
    let traversal = super::guest::execute_with(
        &win_host,
        "merge",
        r#"{"inputs":["C:\\Docs\\report.pdf","C:\\Docs\\appendix.pdf"],"output":"C:\\Docs\\..\\evil.pdf"}"#,
    );
    assert!(traversal.is_err());
}
