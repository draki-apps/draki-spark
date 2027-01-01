//! PNG encoding for QR modules.

use qrcode::{Color, QrCode};

const QUIET_MODULES: usize = 4;
const TARGET_PX: usize = 512;
pub const PNG_SIG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

pub fn render_png(code: &QrCode) -> Vec<u8> {
    let modules = code.width();
    let scale = module_scale(modules);
    let side = modules + QUIET_MODULES * 2;
    let dim = side * scale;
    let colors = code.to_colors();
    let row_bytes = dim * 3;
    let mut raw = Vec::with_capacity(dim * (row_bytes + 1));
    let mut row = vec![255_u8; row_bytes];
    for y in 0..dim {
        row.fill(255);
        let module_y = y / scale;
        if (QUIET_MODULES..QUIET_MODULES + modules).contains(&module_y) {
            let cell_y = module_y - QUIET_MODULES;
            for module_x in 0..modules {
                if colors[cell_y * modules + module_x] == Color::Light {
                    continue;
                }
                let origin = (module_x + QUIET_MODULES) * scale * 3;
                for step in 0..scale {
                    let start = origin + step * 3;
                    row[start] = 0;
                    row[start + 1] = 0;
                    row[start + 2] = 0;
                }
            }
        }
        raw.push(0);
        raw.extend_from_slice(&row);
    }
    let width = u32::try_from(dim).unwrap_or(u32::MAX);
    encode_png(width, width, &raw)
}

fn module_scale(modules: usize) -> usize {
    let side = modules + QUIET_MODULES * 2;
    (TARGET_PX / side).max(1)
}

/// 8-bit RGB PNG. IDAT is a zlib stream of uncompressed DEFLATE stored blocks.
fn encode_png(width: u32, height: u32, raw: &[u8]) -> Vec<u8> {
    let mut ihdr = [0_u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8;
    ihdr[9] = 2;
    let mut png = Vec::with_capacity(raw.len() + 96);
    png.extend_from_slice(PNG_SIG);
    push_chunk(&mut png, *b"IHDR", &ihdr);
    push_chunk(&mut png, *b"IDAT", &zlib_store(raw));
    push_chunk(&mut png, *b"IEND", &[]);
    png
}

fn push_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, &kind);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    out.extend_from_slice(&[0x78, 0x01]);
    let mut offset = 0;
    loop {
        let end = (offset + 65_535).min(data.len());
        let chunk = &data[offset..end];
        let last = end == data.len();
        out.push(u8::from(last));
        let len = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(chunk);
        offset = end;
        if last {
            break;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u64 = 65_521;
    let mut a = 1_u64;
    let mut b = 0_u64;
    for &byte in data {
        a += u64::from(byte);
        b += a;
    }
    a %= MOD;
    b %= MOD;
    u32::try_from((b << 16) | a).unwrap_or(0)
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

pub fn cache_key(content: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in b"spark-qr-v1\0".iter().chain(content.as_bytes()) {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
