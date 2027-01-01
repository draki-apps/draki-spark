use std::collections::HashMap;

use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::pages::{MAX_EXPORT_PAGES, PageRangeError, parse_page_range};

struct PdfHost {
    files: HashMap<String, u64>,
    pdf_text: String,
    ocr: String,
    ops: std::sync::Mutex<Vec<String>>,
}

impl HostApi for PdfHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: Some("/docs".into()),
            selected_files: vec!["/docs/a.pdf".into(), "/docs/b.pdf".into()],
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
        Ok(self.ocr.clone())
    }

    fn fs_write_bytes(&self, _path: &str, _data: &[u8], _owner_only: bool) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn page_ranges_expand_and_cap() {
    assert_eq!(parse_page_range("1-3,5", 10).unwrap(), vec![1, 2, 3, 5]);
    assert_eq!(parse_page_range("all", 3).unwrap(), vec![1, 2, 3]);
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
fn oversized_pdf_is_refused_before_pdf_op() {
    let host = PdfHost {
        files: HashMap::from([
            ("/docs/a.pdf".into(), 256 * 1024 * 1024 + 1),
            ("/docs/b.pdf".into(), 10),
        ]),
        pdf_text: String::new(),
        ocr: String::new(),
        ops: std::sync::Mutex::new(Vec::new()),
    };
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
    assert!(host.ops.lock().unwrap().is_empty());
}

#[test]
fn sparse_extract_falls_back_to_ocr() {
    let host = PdfHost {
        files: HashMap::from([("/docs/a.pdf".into(), 20), ("/docs/b.pdf".into(), 20)]),
        pdf_text: "   ".into(),
        ocr: "recognized page".into(),
        ops: std::sync::Mutex::new(Vec::new()),
    };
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
    assert!(outcome.toast.unwrap().contains("Wrote"));
    assert!(
        host.ops
            .lock()
            .unwrap()
            .iter()
            .any(|op| op.starts_with("extract-text"))
    );
}
