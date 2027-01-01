//! Byte and pixel caps applied before any image is decoded.

pub const MAX_INPUT_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_INPUT_PIXELS: u64 = 64_000_000;

pub fn validate_dimensions(width: u32, height: u32, bytes: u64) -> Result<(), String> {
    if bytes > MAX_INPUT_IMAGE_BYTES {
        return Err(format!(
            "image is {bytes} bytes, over the 64 MiB input limit"
        ));
    }
    if width == 0 || height == 0 {
        return Err("image has empty dimensions".into());
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_INPUT_PIXELS {
        return Err(format!(
            "image is {width}x{height} ({pixels} pixels), over the 64 megapixel limit"
        ));
    }
    Ok(())
}
