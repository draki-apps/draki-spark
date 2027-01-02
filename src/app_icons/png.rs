//! Pure-Rust 8-bit RGBA PNG encoder, header validator, and Win32 BGRA pixel normalization.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

/// Validates the first 24 bytes of a PNG file (`signature + IHDR`) and returns `(width, height)`
/// when both dimensions are non-zero and within `MAX_PNG_DIMENSION`.
pub(super) fn parse_png_dimensions(header: &[u8]) -> Option<(u32, u32)> {
    if header.len() < 24 || &header[0..8] != super::PNG_MAGIC {
        return None;
    }
    let ihdr_len = u32::from_be_bytes([header[8], header[9], header[10], header[11]]);
    if ihdr_len != 13 || &header[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let height = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    if width == 0
        || height == 0
        || width > super::MAX_PNG_DIMENSION
        || height > super::MAX_PNG_DIMENSION
    {
        return None;
    }
    Some((width, height))
}

pub(super) fn bgra_to_rgba_in_place(pixels: &mut [u8]) {
    let mut any_alpha = false;
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        any_alpha |= px[3] != 0;
    }
    if !any_alpha {
        for px in pixels.as_chunks_mut::<4>().0 {
            px[3] = 0xff;
        }
    }
}

/// Encodes raw 8-bit RGBA pixels into a standards-compliant PNG byte buffer.
pub(super) fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0
        || height == 0
        || width > super::MAX_PNG_DIMENSION
        || height > super::MAX_PNG_DIMENSION
    {
        return None;
    }
    let row_bytes = usize::try_from(width).ok()?.checked_mul(4)?;
    let h = usize::try_from(height).ok()?;
    if rgba.len() != row_bytes.checked_mul(h)? {
        return None;
    }
    let mut raw = Vec::with_capacity(h.checked_mul(row_bytes + 1)?);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = raw.chunks(0xffff).collect();
    for (idx, block) in chunks.iter().enumerate() {
        zlib.push(u8::from(idx + 1 == chunks.len()));
        let len = u16::try_from(block.len()).ok()?;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(super::PNG_MAGIC);
    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 6;
    if !write_png_chunk(&mut png, *b"IHDR", &ihdr)
        || !write_png_chunk(&mut png, *b"IDAT", &zlib)
        || !write_png_chunk(&mut png, *b"IEND", &[])
    {
        return None;
    }
    Some(png)
}

fn write_png_chunk(out: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) -> bool {
    let Ok(len) = u32::try_from(payload.len()) else {
        return false;
    };
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(payload);
    let mut crc = 0xffff_ffff_u32;
    for &byte in kind.iter().chain(payload.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
    true
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}
