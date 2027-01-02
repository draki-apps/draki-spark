//! Pure-Rust QR decoding with byte/pixel bomb guards and hardened UTF-8/CJK payload decoding.

use image::{DynamicImage, GrayImage, ImageReader};
use std::io::Cursor;

pub const MAX_QR_IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_QR_PIXELS: u64 = 64_000_000;
const MAX_ORIGINAL_EDGE: u32 = 1_800;

pub fn decode_qr_bytes(bytes: &[u8]) -> Result<Vec<String>, String> {
    if bytes.is_empty() {
        return Err("QR image is empty".into());
    }
    if bytes.len() > MAX_QR_IMAGE_BYTES {
        return Err("QR image exceeds the 32 MiB limit".into());
    }
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?;
    let (width, height) = reader.into_dimensions().map_err(|err| err.to_string())?;
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_QR_PIXELS || width == 0 || height == 0 {
        return Err(format!(
            "QR image is {width}x{height}, over the 64 megapixel limit"
        ));
    }
    let decoded = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())?;
    Ok(decode_dynamic(decoded))
}

fn decode_dynamic(image: DynamicImage) -> Vec<String> {
    let gray = cap_edge(&image.to_luma8(), MAX_ORIGINAL_EDGE);
    let mut found = Vec::new();
    scan(&gray, &mut found);
    if found.is_empty() {
        let mut inverted = gray;
        image::imageops::colorops::invert(&mut inverted);
        scan(&inverted, &mut found);
    }
    found
}

fn cap_edge(image: &GrayImage, max_edge: u32) -> GrayImage {
    let edge = image.width().max(image.height());
    if edge <= max_edge || edge == 0 {
        return image.clone();
    }
    let width = (u64::from(image.width()) * u64::from(max_edge) / u64::from(edge)).max(1) as u32;
    let height = (u64::from(image.height()) * u64::from(max_edge) / u64::from(edge)).max(1) as u32;
    image::imageops::resize(image, width, height, image::imageops::FilterType::Triangle)
}

fn scan(gray: &GrayImage, found: &mut Vec<String>) {
    let owned = gray.clone();
    let mut prepared = rqrr::PreparedImage::prepare(owned);
    for grid in prepared.detect_grids() {
        let mut raw = Vec::new();
        if grid.decode_to(&mut raw).is_ok() {
            let payload = decode_qr_payload_bytes(&raw);
            if !payload.is_empty() && !found.iter().any(|item| item == &payload) {
                found.push(payload);
            }
        }
    }
}

/// Decodes raw QR segment bytes into sanitized UTF-8 text.
///
/// Prefers strict UTF-8 (covering modern CJK/emoji Byte-mode QR codes), falls back to
/// ISO-8859-1 when all bytes match the ISO/IEC 18004 Latin-1 Byte-mode repertoire,
/// and uses lossy UTF-8 otherwise so non-UTF-8 QR codes never fail silently.
pub fn decode_qr_payload_bytes(raw: &[u8]) -> String {
    let raw = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    let text = match std::str::from_utf8(raw) {
        Ok(valid) => valid.to_owned(),
        Err(_) if is_iso_8859_1_repertoire(raw) => raw.iter().map(|&b| b as char).collect(),
        Err(_) => String::from_utf8_lossy(raw).into_owned(),
    };
    sanitize_decoded_text(&text)
}

fn is_iso_8859_1_repertoire(raw: &[u8]) -> bool {
    raw.iter()
        .all(|&b| matches!(b, 0x09 | 0x0A | 0x0D | 0x20..=0x7E | 0xA0..=0xFF))
}

/// Strips BOM, NULs, bidi-override characters, and non-whitespace control codes while
/// preserving CJK text, fullwidth spaces, emoji, tabs, and normalized `\n` line breaks.
pub fn sanitize_decoded_text(input: &str) -> String {
    let without_bom = input.trim_start_matches('\u{FEFF}');
    let normalized = without_bom.replace("\r\n", "\n").replace('\r', "\n");
    let filtered: String = normalized
        .chars()
        .filter(|&ch| {
            if matches!(ch, '\n' | '\t') {
                return true;
            }
            !ch.is_control() && !is_bidi_override(ch)
        })
        .collect();
    filtered
        .trim_matches(|ch: char| ch.is_ascii_whitespace())
        .to_owned()
}

fn is_bidi_override(ch: char) -> bool {
    matches!(
        ch,
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}
