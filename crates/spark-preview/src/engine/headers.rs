#![allow(unused_imports)]
#[allow(unused_imports)]
use std::fs::File;

use std::io::{Read, Seek, SeekFrom, Write};

use std::path::{Path, PathBuf};

#[cfg(not(target_os = "macos"))]
use std::process::{Command, Stdio};

#[cfg(not(target_os = "macos"))]
use std::time::Instant;

use std::time::{Duration, UNIX_EPOCH};

use ab_glyph::{Font, ScaleFont};

use crate::model::{FilePreview, PreviewDirEntry};

#[allow(unused_imports)]
use super::*;

pub(super) fn image_pixel_size(path: &Path) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    if let Some(size) = platform_image_size(path)
        && size.0 > 0
        && size.1 > 0
    {
        return Some(size);
    }
    #[cfg(not(target_os = "macos"))]
    if let Some(size) = image::image_dimensions(path)
        .ok()
        .and_then(|(width, height)| positive_size(width, height))
    {
        return Some(size);
    }
    let bytes = read_prefix(path, 1024 * 1024)?;
    header_dimensions(&bytes)
}

pub(super) fn read_prefix(path: &Path, max: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let mut buffer = vec![0_u8; max];
    let read = file.read(&mut buffer).ok()?;
    buffer.truncate(read);
    Some(buffer)
}

pub(super) fn header_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    png_dimensions(data)
        .or_else(|| gif_dimensions(data))
        .or_else(|| bmp_dimensions(data))
        .or_else(|| webp_dimensions(data))
        .or_else(|| jpeg_dimensions(data))
}

pub(super) fn png_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 24 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
    positive_size(width, height)
}

pub(super) fn gif_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 10 || (&data[..6] != b"GIF87a" && &data[..6] != b"GIF89a") {
        return None;
    }
    let width = u16::from_le_bytes([data[6], data[7]]) as u32;
    let height = u16::from_le_bytes([data[8], data[9]]) as u32;
    positive_size(width, height)
}

pub(super) fn bmp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 26 || &data[..2] != b"BM" {
        return None;
    }
    let header = u32::from_le_bytes(data[14..18].try_into().ok()?);
    if header == 12 {
        if data.len() < 22 {
            return None;
        }
        let width = u16::from_le_bytes([data[18], data[19]]) as u32;
        let height = u16::from_le_bytes([data[20], data[21]]) as u32;
        return positive_size(width, height);
    }
    let width = i32::from_le_bytes(data[18..22].try_into().ok()?).unsigned_abs();
    let height = i32::from_le_bytes(data[22..26].try_into().ok()?).unsigned_abs();
    positive_size(width, height)
}

pub(super) fn webp_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 30 || &data[..4] != b"RIFF" || &data[8..12] != b"WEBP" {
        return None;
    }
    let mut offset = 12usize;
    while offset + 8 <= data.len() {
        let tag = &data[offset..offset + 4];
        let size = u32::from_le_bytes(data[offset + 4..offset + 8].try_into().ok()?) as usize;
        let payload = offset + 8;
        if tag == b"VP8X" && data.len() >= payload + 10 {
            let width = 1 + u32::from_le_bytes([
                data[payload + 4],
                data[payload + 5],
                data[payload + 6],
                0,
            ]);
            let height = 1 + u32::from_le_bytes([
                data[payload + 7],
                data[payload + 8],
                data[payload + 9],
                0,
            ]);
            return positive_size(width, height);
        }
        if tag == b"VP8 " && data.len() >= payload + 10 {
            let keyframe = data[payload] & 1 == 0;
            if keyframe && data[payload + 3..payload + 6] == [0x9d, 0x01, 0x2a] {
                let width =
                    u32::from(u16::from_le_bytes([data[payload + 6], data[payload + 7]])) & 0x3fff;
                let height =
                    u32::from(u16::from_le_bytes([data[payload + 8], data[payload + 9]])) & 0x3fff;
                return positive_size(width, height);
            }
        }
        if tag == b"VP8L" && data.len() >= payload + 5 && data[payload] == 0x2f {
            let bits = u32::from_le_bytes(data[payload + 1..payload + 5].try_into().ok()?);
            let width = (bits & 0x3fff) + 1;
            let height = ((bits >> 14) & 0x3fff) + 1;
            return positive_size(width, height);
        }
        let padded = size + (size & 1);
        offset = payload.checked_add(padded)?;
    }
    None
}

pub(super) fn jpeg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut index = 2usize;
    while index + 1 < data.len() {
        if data[index] != 0xff {
            return None;
        }
        while index < data.len() && data[index] == 0xff {
            index += 1;
        }
        if index >= data.len() {
            return None;
        }
        let marker = data[index];
        index += 1;
        if marker == 0x01 || marker == 0xd8 || (0xd0..=0xd9).contains(&marker) {
            continue;
        }
        if index + 1 >= data.len() {
            return None;
        }
        let length = usize::from(u16::from_be_bytes([data[index], data[index + 1]]));
        if length < 2 || index.checked_add(length)? > data.len() {
            return None;
        }
        let sof = matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        );
        if sof {
            if length < 7 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([data[index + 3], data[index + 4]]));
            let width = u32::from(u16::from_be_bytes([data[index + 5], data[index + 6]]));
            return positive_size(width, height);
        }
        if marker == 0xda {
            return None;
        }
        index += length;
    }
    None
}

pub(super) fn positive_size(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

pub(super) fn png_file_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut file = File::open(path).ok()?;
    let mut header = [0_u8; 24];
    file.read_exact(&mut header).ok()?;
    png_dimensions(&header)
}
