use image::{Rgb, RgbImage};

use super::decode::{MAX_QR_IMAGE_BYTES, MAX_QR_PIXELS, decode_qr_bytes};
use super::route::{is_javascript, is_safe_web_url, route_payload};

#[test]
fn routes_otpauth_https_and_javascript() {
    let otp = route_payload("otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example");
    assert_eq!(
        otp.replace_query.as_deref(),
        Some("otp add otpauth://totp/Example:ada?secret=JBSWY3DPEHPK3PXP&issuer=Example")
    );
    assert!(otp.open_url.is_none());
    let web = route_payload("https://example.com/path");
    assert_eq!(web.open_url.as_deref(), Some("https://example.com/path"));
    assert_eq!(web.copy_text.as_deref(), Some("https://example.com/path"));
    let script = route_payload("javascript:alert(1)");
    assert!(script.open_url.is_none());
    assert!(
        script
            .copy_text
            .as_deref()
            .unwrap()
            .starts_with("javascript:")
    );
    assert!(is_javascript("JaVaScRiPt:alert(1)"));
    assert!(!is_safe_web_url("javascript:alert(1)"));
    assert!(!is_safe_web_url("http://bad host"));
}

#[test]
fn rejects_pixel_and_byte_bombs_before_decode() {
    let huge = vec![0u8; MAX_QR_IMAGE_BYTES + 1];
    let err = decode_qr_bytes(&huge).unwrap_err();
    assert!(err.contains("32 MiB"), "{err}");
    assert_eq!(MAX_QR_PIXELS, 64_000_000);
    let image = RgbImage::from_pixel(2, 2, Rgb([255, 255, 255]));
    let mut png = Vec::new();
    {
        use image::ImageEncoder;
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(image.as_raw(), 2, 2, image::ExtendedColorType::Rgb8)
            .unwrap();
    }
    assert!(decode_qr_bytes(&png).unwrap().is_empty());
}
