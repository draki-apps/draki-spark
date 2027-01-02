use image::{Rgb, RgbImage};
use spark_plugin_guest::{ActiveContext, HostApi, QueryInput};

use super::decode::{
    MAX_QR_IMAGE_BYTES, decode_qr_bytes, decode_qr_payload_bytes, sanitize_decoded_text,
};
use super::guest::{execute_with, query_with};
use super::route::{OpenableScheme, classify_openable_url, is_javascript, route_payload};

struct MockOcrHost {
    capture_path: Option<String>,
    ocr_text: String,
    file_bytes: Vec<u8>,
    selected_files: Vec<String>,
}

impl HostApi for MockOcrHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: self.selected_files.clone(),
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

    fn capture_screen_region(&self) -> Result<Option<String>, String> {
        Ok(self.capture_path.clone())
    }

    fn ocr_recognize(&self, _image_path: &str) -> Result<String, String> {
        Ok(self.ocr_text.clone())
    }

    fn fs_read_bytes(&self, _path: &str) -> Result<Vec<u8>, String> {
        Ok(self.file_bytes.clone())
    }
}

fn blank_png() -> Vec<u8> {
    let image = RgbImage::from_pixel(4, 4, Rgb([255, 255, 255]));
    let mut png = Vec::new();
    use image::ImageEncoder;
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(image.as_raw(), 4, 4, image::ExtendedColorType::Rgb8)
        .unwrap();
    png
}

#[test]
fn routes_only_http_https_and_mailto_to_open_url_and_copies_everything_else() {
    let otp = route_payload("otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example");
    assert_eq!(
        otp.replace_query.as_deref(),
        Some("otp add otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example")
    );
    assert!(otp.open_url.is_none());

    // Multi-line injected otpauth must NOT inject into replace_query.
    let multiline_otp = route_payload("otpauth://totp/Test?secret=ABC\nextra");
    assert!(multiline_otp.replace_query.is_none());
    assert!(multiline_otp.open_url.is_none());
    assert!(multiline_otp.copy_text.is_some());

    // Allowed OpenUrl schemes: http, https, mailto.
    for allowed in [
        "https://example.com/path?q=1",
        "http://example.org/docs",
        "mailto:security@example.com?subject=Hello",
    ] {
        let out = route_payload(allowed);
        assert_eq!(
            out.open_url.as_deref(),
            Some(allowed),
            "expected open_url for {allowed}"
        );
        assert_eq!(out.copy_text.as_deref(), Some(allowed));
        assert!(classify_openable_url(allowed).is_some());
    }
    assert_eq!(
        classify_openable_url("https://example.com"),
        Some(OpenableScheme::Https)
    );
    assert_eq!(
        classify_openable_url("mailto:ada@example.com"),
        Some(OpenableScheme::Mailto)
    );

    // Blocked schemes must copy text only and NEVER populate open_url.
    for blocked in [
        "javascript:alert(1)",
        "JaVaScRiPt:fetch('//evil')",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "file:///etc/passwd",
        "ftp://files.example.com/pub.zip",
        "smb://fileserver/share",
        "ssh://git@example.com/repo",
        "tel:+15551234567",
        "ms-msdt:/id%20PCWDiagnostic",
        "mailto:",
        "mailto:?subject=NoRecipient",
        "mailto:not-an-email",
        "http://bad host",
        "https://",
        "二维码中文内容：你好世界 🚀",
    ] {
        let out = route_payload(blocked);
        assert!(
            out.open_url.is_none(),
            "blocked payload {blocked:?} must never set open_url"
        );
        assert!(
            out.copy_text.is_some(),
            "expected copy_text for {blocked:?}"
        );
        assert!(
            classify_openable_url(blocked).is_none(),
            "expected None for {blocked:?}"
        );
    }
    assert!(is_javascript("JaVaScRiPt:alert(1)"));
}

#[test]
fn decodes_utf8_cjk_latin1_and_strips_bom_nul_and_bidi_controls() {
    let cjk_with_bom = b"\xEF\xBB\xBF\xE4\xBD\xA0\xE5\xA5\xBD\xEF\xBC\x8C\xE4\xBA\x8C\xE7\xBB\xB4\xE7\xA0\x81\r\n\xE7\xAC\xAC\xE4\xBA\x8C\xE8\xA1\x8C\x00";
    assert_eq!(
        decode_qr_payload_bytes(cjk_with_bom),
        "你好，二维码\n第二行"
    );

    // ISO-8859-1 Byte-mode QR payload ("Café £50").
    let latin1 = b"Caf\xE9 \xA350";
    assert_eq!(decode_qr_payload_bytes(latin1), "Café £50");

    // Bidi-override spoofing chars (U+202E RLO) are stripped cleanly.
    let bidi = "safe\u{202E}txt.exe\u{202C}";
    assert_eq!(sanitize_decoded_text(bidi), "safetxt.exe");
}

fn png_header_only(width: u32, height: u32) -> Vec<u8> {
    fn crc32(kind: [u8; 4], data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in kind.iter().chain(data.iter()) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }
    fn push_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(kind, data).to_be_bytes());
    }
    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    let mut png = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
    push_chunk(&mut png, *b"IHDR", &ihdr);
    push_chunk(&mut png, *b"IDAT", &[0x78, 0x01]);
    push_chunk(&mut png, *b"IEND", &[]);
    png
}

/// Version 1-L QR bitmatrix encoding `"https://draki.dev"`.
const DRAKI_QR_V1: &[&str; 21] = &[
    "#######..##...#######",
    "#.....#.......#.....#",
    "#.###.#.###.#.#.###.#",
    "#.###.#...#...#.###.#",
    "#.###.#..##...#.###.#",
    "#.....#..##...#.....#",
    "#######.#.#.#.#######",
    "........##.##........",
    "###.#####.##.##...#..",
    ".#..##.....##.###...#",
    "#.#..##..##.##..#.###",
    "...###.##.......#..#.",
    "##.##.#...#....#.#...",
    "........#.###..##..##",
    "#######.#####.#.#.###",
    "#.....#.##..#..##....",
    "#.###.#.#....#...#..#",
    "#.###.#..#.###..##...",
    "#.###.#.#####...#.#.#",
    "#.....#.#.......#..#.",
    "#######.###.#...##.##",
];

fn sample_qr_png(inverted: bool) -> Vec<u8> {
    use image::ImageEncoder;

    let modules = 21_u32;
    let quiet = 4_u32;
    let scale = 6_u32;
    let side = (modules + quiet * 2) * scale;
    let (fg, bg) = if inverted {
        (Rgb([255, 255, 255]), Rgb([0, 0, 0]))
    } else {
        (Rgb([0, 0, 0]), Rgb([255, 255, 255]))
    };
    let mut img = RgbImage::from_pixel(side, side, bg);
    for (my, row) in DRAKI_QR_V1.iter().enumerate() {
        for (mx, ch) in row.bytes().enumerate() {
            if ch == b'#' {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (mx as u32 + quiet) * scale + dx;
                        let py = (my as u32 + quiet) * scale + dy;
                        img.put_pixel(px, py, fg);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(img.as_raw(), side, side, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

#[test]
fn rejects_pixel_and_byte_bombs_and_empty_bytes_before_decode() {
    assert!(decode_qr_bytes(&[]).unwrap_err().contains("empty"));
    let huge = vec![0u8; MAX_QR_IMAGE_BYTES + 1];
    let err = decode_qr_bytes(&huge).unwrap_err();
    assert!(err.contains("32 MiB"), "{err}");

    let pixel_bomb = png_header_only(10_000, 10_000);
    assert!(pixel_bomb.len() < 128);
    let bomb_err = decode_qr_bytes(&pixel_bomb).unwrap_err();
    assert!(
        bomb_err.contains("10000x10000") && bomb_err.contains("64 megapixel"),
        "expected pixel-bomb rejection, got: {bomb_err}"
    );

    assert!(decode_qr_bytes(&blank_png()).unwrap().is_empty());
}

#[test]
fn decodes_real_standard_and_dark_mode_inverted_qr_pngs_and_prioritizes_qr_in_actions() {
    assert_eq!(
        decode_qr_bytes(&sample_qr_png(false)).unwrap(),
        vec!["https://draki.dev"]
    );
    assert_eq!(
        decode_qr_bytes(&sample_qr_png(true)).unwrap(),
        vec!["https://draki.dev"]
    );

    let qr_host = MockOcrHost {
        capture_path: Some("/tmp/qr-shot.png".into()),
        ocr_text: "fallback OCR text that must not win over QR".into(),
        file_bytes: sample_qr_png(true),
        selected_files: vec!["/tmp/qr-shot.png".into()],
    };
    let cap_out = execute_with(&qr_host, "capture", "").unwrap();
    assert_eq!(cap_out.open_url.as_deref(), Some("https://draki.dev"));
    assert_eq!(cap_out.copy_text.as_deref(), Some("https://draki.dev"));

    let file_qr_out = execute_with(&qr_host, "qr-file", "/tmp/qr-shot.png").unwrap();
    assert_eq!(file_qr_out.open_url.as_deref(), Some("https://draki.dev"));

    let file_ocr_out = execute_with(&qr_host, "ocr-file", "/work/diagram.heic").unwrap();
    assert_eq!(
        file_ocr_out.copy_text.as_deref(),
        Some("fallback OCR text that must not win over QR")
    );
}

#[test]
fn surfaces_actionable_feedback_on_cancelled_empty_and_blank_captures_and_cjk_ocr() {
    // 1. User cancels region selection -> actionable toast, launcher stays non-crashing.
    let cancelled_host = MockOcrHost {
        capture_path: None,
        ocr_text: String::new(),
        file_bytes: Vec::new(),
        selected_files: vec!["/work/diagram.heic".into(), "/work/qr.png".into()],
    };
    let cancel_out = execute_with(&cancelled_host, "capture", "").unwrap();
    assert!(cancel_out.copy_text.is_none());
    assert!(
        cancel_out
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("Capture cancelled") && t.contains("select"))
    );

    // Capture row does not carry an empty copy action, and HEIC gets OCR row while PNG gets both.
    let rows = query_with(
        &cancelled_host,
        &QueryInput {
            raw_query: "ocr".into(),
            trigger: Some("ocr".into()),
            terms: String::new(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(rows[0].secondary_actions.is_empty());
    assert!(
        rows.iter()
            .any(|r| r.id == "ocr-qr:file:/work/diagram.heic")
    );
    assert!(!rows.iter().any(|r| r.id == "ocr-qr:qr:/work/diagram.heic"));
    assert!(rows.iter().any(|r| r.id == "ocr-qr:qr:/work/qr.png"));

    // 2. Empty 0-byte capture -> clear feedback.
    let empty_host = MockOcrHost {
        capture_path: Some("/tmp/empty.png".into()),
        ocr_text: "   \n\0 ".into(),
        file_bytes: Vec::new(),
        selected_files: Vec::new(),
    };
    let empty_out = execute_with(&empty_host, "capture", "").unwrap();
    assert!(empty_out.copy_text.is_none());
    assert!(
        empty_out
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("empty"))
    );

    // 3. Valid blank PNG with no text or QR -> actionable zoom/contrast hint.
    let blank_host = MockOcrHost {
        capture_path: Some("/tmp/blank.png".into()),
        ocr_text: String::new(),
        file_bytes: blank_png(),
        selected_files: Vec::new(),
    };
    let blank_out = execute_with(&blank_host, "capture", "").unwrap();
    assert!(blank_out.copy_text.is_none());
    assert!(
        blank_out
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("No text or QR code"))
    );
    let no_qr_file = execute_with(&blank_host, "qr-file", "/tmp/blank.png").unwrap();
    assert!(
        no_qr_file
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("No QR code found"))
    );

    // 4. CJK + multilingual OCR capture copies normalized text cleanly.
    let cjk_host = MockOcrHost {
        capture_path: Some("/tmp/cjk.png".into()),
        ocr_text: "\u{FEFF}  识别结果：Spark 极速启动器\r\n第二行 日本語テスト  ".into(),
        file_bytes: blank_png(),
        selected_files: Vec::new(),
    };
    let cjk_out = execute_with(&cjk_host, "capture", "").unwrap();
    assert_eq!(
        cjk_out.copy_text.as_deref(),
        Some("识别结果：Spark 极速启动器\n第二行 日本語テスト")
    );
}
