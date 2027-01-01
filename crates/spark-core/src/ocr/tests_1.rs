#![allow(unused_imports)]
use super::*;

use super::portal::{
    PortalScreenshotOutcome, cleanup_portal_stdout_file, parse_file_uri_to_path,
    parse_portal_screenshot_response, relocate_and_cleanup_portal_file,
};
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

#[test]
fn portal_screenshot_gvariant_parser_handles_saved_cancel_and_malformed() {
    assert_eq!(
        parse_portal_screenshot_response(
            "(uint32 0, {'uri': <'file:///tmp/Screenshot%202027-01-02%2006-50.png'>})"
        ),
        PortalScreenshotOutcome::SavedUri(
            "file:///tmp/Screenshot%202027-01-02%2006-50.png".to_owned()
        )
    );
    assert_eq!(
        parse_portal_screenshot_response("(0, {\"uri\": <string \"file:///var/tmp/ocr.png\">})"),
        PortalScreenshotOutcome::SavedUri("file:///var/tmp/ocr.png".to_owned())
    );
    assert_eq!(
        parse_portal_screenshot_response("({'uri': <'file:///tmp/direct.png'>},)"),
        PortalScreenshotOutcome::SavedUri("file:///tmp/direct.png".to_owned())
    );
    assert_eq!(
        parse_portal_screenshot_response("(uint32 1, @a{sv} {})"),
        PortalScreenshotOutcome::Cancelled
    );
    assert_eq!(
        parse_portal_screenshot_response("(1, {})"),
        PortalScreenshotOutcome::Cancelled
    );
    assert_eq!(
        parse_portal_screenshot_response("(uint32 2, @a{sv} {})"),
        PortalScreenshotOutcome::Unavailable
    );

    for bad in [
        "",
        "   ",
        "(uint32 0, @a{sv} {})",
        "(uint32 7, {'uri': <'file:///tmp/a.png'>})",
        "(uint32 0, {'uri': <''>})",
        "Error: GDBus.Error:org.freedesktop.DBus.Error.UnknownMethod",
    ] {
        assert_eq!(
            parse_portal_screenshot_response(bad),
            PortalScreenshotOutcome::Malformed,
            "expected Malformed for {bad:?}"
        );
    }
}

#[test]
fn portal_file_uri_parser_decodes_paths_and_rejects_remote_or_nul_uris() {
    assert_eq!(
        parse_file_uri_to_path("file:///tmp/Screenshot%20from%202027%20%231.png"),
        Some(PathBuf::from("/tmp/Screenshot from 2027 #1.png"))
    );
    assert_eq!(
        parse_file_uri_to_path("FILE://localhost/run/user/1000/doc/4a2b/%E6%88%AA%E5%9B%BE.png"),
        Some(PathBuf::from("/run/user/1000/doc/4a2b/截图.png"))
    );
    assert_eq!(
        parse_file_uri_to_path("file:///C:/Temp/spark%20ocr.png"),
        Some(PathBuf::from("C:/Temp/spark ocr.png"))
    );

    for invalid in [
        "",
        "file://",
        "file:///",
        "https://example.com/shot.png",
        "file://remote-host/tmp/shot.png",
        "file:///tmp/bad%00nul.png",
        "file:///tmp/bad%2Ghex.png",
        "file:///tmp/bad%2",
        "file:///tmp/shot.png?query=1",
        "file:///tmp/shot.png#frag",
    ] {
        assert_eq!(
            parse_file_uri_to_path(invalid),
            None,
            "must reject {invalid:?}"
        );
    }
}

#[test]
fn portal_relocate_and_cleanup_removes_temp_screenshot_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let portal_file = dir.path().join("portal-source.png");
    let out_file = dir.path().join("spark-dest.png");
    std::fs::write(&portal_file, MINIMAL_1X1_PNG).unwrap();

    relocate_and_cleanup_portal_file(&portal_file, &out_file).unwrap();
    assert!(!portal_file.exists(), "portal temp file must be cleaned up");
    assert!(out_file.is_file(), "destination PNG must exist");
    assert_eq!(
        png_dimensions(&std::fs::read(&out_file).unwrap()),
        Some((1, 1))
    );

    // Cancel cleanup also deletes any portal URI emitted just before cancellation.
    let late_file = dir.path().join("late-portal.png");
    std::fs::write(&late_file, MINIMAL_1X1_PNG).unwrap();
    let payload = format!("(uint32 0, {{'uri': <'file://{}'>}})", late_file.display());
    cleanup_portal_stdout_file(payload.as_bytes());
    assert!(
        !late_file.exists(),
        "late portal temp file must be cleaned up"
    );
}
