#![allow(unused_imports)]
use super::*;

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn read_macos_clipboard_png_does_not_panic() {
    match read_macos_clipboard_png() {
        None => {}
        Some((bytes, width, height)) => {
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert!(width > 0 && height > 0);
            assert_eq!(png_dimensions(&bytes), Some((width, height)));
        }
    }
}

#[test]
fn png_dimensions_reads_big_endian_ihdr() {
    let png = sample_png(0x1234, 0x00AB);
    assert_eq!(png_dimensions(&png), Some((0x1234, 0x00AB)));
    assert_eq!(png.len(), 33);
}

#[test]
fn png_dimensions_rejects_truncated_bad_magic_and_zero_dimensions() {
    let png = sample_png(32, 16);
    assert_eq!(png_dimensions(&png[..png.len() - 1]), None);
    assert_eq!(png_dimensions(&png[..8]), None);
    assert_eq!(png_dimensions(b""), None);

    let mut bad_magic = png.clone();
    bad_magic[0] = 0;
    assert_eq!(png_dimensions(&bad_magic), None);

    let mut bad_length = png.clone();
    bad_length[8..12].copy_from_slice(&12u32.to_be_bytes());
    assert_eq!(png_dimensions(&bad_length), None);

    let mut bad_type = png.clone();
    bad_type[12..16].copy_from_slice(b"IHDX");
    assert_eq!(png_dimensions(&bad_type), None);

    assert_eq!(png_dimensions(&sample_png(0, 10)), None);
    assert_eq!(png_dimensions(&sample_png(10, 0)), None);
}

#[test]
fn ocr_backend_available_is_consistent() {
    let first = ocr_backend_available();
    let second = ocr_backend_available();
    assert_eq!(first, second);
    #[cfg(target_os = "macos")]
    assert!(first, "macOS Vision OCR is always available");
}

#[tokio::test]
async fn cancelled_ocr_returns_empty_string() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    let text = recognize_text_async(PathBuf::from("unused.png"), cancel)
        .await
        .expect("cancelled ocr");
    assert!(text.is_empty());
}

#[tokio::test]
async fn cancelled_capture_returns_none() {
    let cancel = CancellationToken::new();
    cancel.cancel();
    let captured = capture_screen_region_png(cancel)
        .await
        .expect("cancelled capture");
    assert!(captured.is_none());
}

#[test]
fn recognize_text_from_rendered_png_offline() {
    let missing = recognize_text_from_image(Path::new("missing.png"));
    assert!(
        missing.is_err(),
        "missing image should error on every platform"
    );

    #[cfg(target_os = "macos")]
    {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("ocr-sample.png");
        let rendered = render::render_ocr_sample(&path);
        if !rendered || !render::graphics_session_available() {
            assert!(
                !render::graphics_session_available(),
                "failed to render an OCR sample on an active graphics session"
            );
            return;
        }
        let text = recognize_text_from_image(&path).expect("vision ocr");
        let upper = text.to_ascii_uppercase();
        assert!(
            upper.contains("404") || upper.contains("ERROR") || upper.contains("ABC123"),
            "ocr text was {text:?}"
        );
        let async_text = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime")
            .block_on(recognize_text_async(path, CancellationToken::new()))
            .expect("async ocr");
        assert_eq!(async_text, text);
    }
}
