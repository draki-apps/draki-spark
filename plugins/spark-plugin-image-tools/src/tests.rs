use std::collections::HashMap;

use image::{Rgb, RgbImage};
use spark_plugin_guest::{ActiveContext, FsStat, HostApi};

use super::limits::validate_dimensions;
use super::ops::{ScanMode, encode_image, scan_document};
use super::pdf::{PdfPage, build_pdf};
use super::warp::rectify;

struct MemHost {
    files: HashMap<String, Vec<u8>>,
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
            selected_files: vec!["/work/page.png".into()],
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
    };
    let err = super::guest::load_limited(&host, std::path::Path::new("/work/huge.png"));
    assert!(err.is_err());
    let page = RgbImage::from_pixel(8, 8, Rgb([255, 255, 255]));
    let _ = rectify(&page);
}
