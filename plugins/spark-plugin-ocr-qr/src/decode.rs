//! Pure-Rust QR decoding with byte and pixel bomb guards.

use image::{DynamicImage, GrayImage, ImageReader};
use std::io::Cursor;

pub const MAX_QR_IMAGE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_QR_PIXELS: u64 = 64_000_000;
const MAX_ORIGINAL_EDGE: u32 = 1_800;

pub fn decode_qr_bytes(bytes: &[u8]) -> Result<Vec<String>, String> {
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
        if let Ok((_meta, payload)) = grid.decode() {
            let payload = payload.trim();
            if !payload.is_empty() && !found.iter().any(|item| item == payload) {
                found.push(payload.to_owned());
            }
        }
    }
}
