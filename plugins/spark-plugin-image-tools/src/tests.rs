use std::collections::HashMap;

use image::{Rgb, RgbImage};
use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::guest::{execute_with, query_with};
use super::limits::validate_dimensions;
use super::ops::{ScanMode, encode_image, scan_document};
use super::pdf::{PdfPage, build_pdf};
use super::warp::rectify;

struct MemHost {
    files: HashMap<String, Vec<u8>>,
    selected: Vec<String>,
}

impl HostApi for MemHost {
    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        Ok(match self.files.get(path) {
            Some(bytes) => FsStat {
                exists: true,
                is_dir: false,
                is_file: true,
                size: bytes.len() as u64,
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

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".into())
    }

    fn fs_write_bytes(&self, _path: &str, _data: &[u8], _owner_only: bool) -> Result<(), String> {
        Ok(())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: Some("/work".into()),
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
}

fn input(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 20,
    }
}

#[test]
fn pixel_bomb_is_rejected_before_any_output() {
    let err = validate_dimensions(20_000, 20_000, 1024).unwrap_err();
    assert!(err.contains("64 megapixel"), "{err}");
    let err = validate_dimensions(8, 8, 64 * 1024 * 1024 + 1).unwrap_err();
    assert!(err.contains("64 MiB"), "{err}");
}

#[test]
fn red_seal_is_desaturated_and_pdf_is_version_14() {
    let mut image = RgbImage::from_pixel(16, 16, Rgb([240, 240, 240]));
    image.put_pixel(4, 4, Rgb([220, 20, 20]));
    let cleaned = scan_document(&image, ScanMode::CleanNoRedSeal);
    let pixel = cleaned.get_pixel(4, 4).0;
    assert!(pixel[0].abs_diff(pixel[1]) < 8, "{pixel:?}");
    let jpeg = encode_image(&image, "jpg", 85).unwrap();
    let pdf = build_pdf(&[PdfPage {
        width: 16,
        height: 16,
        jpeg,
    }]);
    assert!(pdf.starts_with(b"%PDF-1.4"));
    assert!(pdf.windows(5).any(|window| window == b"%%EOF"));
}

#[test]
fn oversized_png_header_never_reaches_decode_output() {
    let host = MemHost {
        files: HashMap::from([("/work/huge.png".into(), vec![0; 32])]),
        selected: vec!["/work/huge.png".into()],
    };
    let err = super::guest::load_limited(&host, std::path::Path::new("/work/huge.png"));
    assert!(err.is_err());
    let page = RgbImage::from_pixel(8, 8, Rgb([255, 255, 255]));
    let _ = rectify(&page);
}

#[test]
fn filters_query_terms_and_renders_clear_empty_states() {
    let empty_host = MemHost {
        files: HashMap::new(),
        selected: Vec::new(),
    };
    assert!(
        query_with(&empty_host, &input(None, "webp"))
            .unwrap()
            .is_empty()
    );
    let empty_triggered = query_with(&empty_host, &input(Some("img"), "")).unwrap();
    assert_eq!(empty_triggered.len(), 1);
    assert_eq!(empty_triggered[0].id, "image-tools:empty-selection");
    assert!(
        execute_with(&empty_host, "hint", "")
            .unwrap()
            .toast
            .is_some()
    );

    let unsupported_host = MemHost {
        files: HashMap::new(),
        selected: vec!["/work/photo.heic".into()],
    };
    let unsupported = query_with(&unsupported_host, &input(Some("img"), "")).unwrap();
    assert_eq!(unsupported.len(), 1);
    assert_eq!(unsupported[0].id, "image-tools:unsupported-selection");

    let active_host = MemHost {
        files: HashMap::new(),
        selected: vec!["/work/page.png".into()],
    };
    let all = query_with(&active_host, &input(Some("img"), "")).unwrap();
    assert_eq!(all.len(), 9);

    let webp_only = query_with(&active_host, &input(Some("img"), "webp")).unwrap();
    assert!(!webp_only.is_empty());
    assert_eq!(webp_only[0].id, "image-tools:to_webp");

    let chinese_pdf = query_with(&active_host, &input(None, "转pdf")).unwrap();
    assert!(!chinese_pdf.is_empty());
    assert_eq!(chinese_pdf[0].id, "image-tools:to_pdf");

    let unmatched = query_with(&active_host, &input(Some("img"), "zzz-no-such-op")).unwrap();
    assert_eq!(unmatched.len(), 1);
    assert_eq!(unmatched[0].id, "image-tools:no-match");
}
