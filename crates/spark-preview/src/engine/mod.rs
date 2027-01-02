//! Rich file previews: rasters, fonts, PDF pages, Office text, media, and ZIP listings.
//!
//! macOS can render with ImageIO, PDFKit, AVFoundation, and QuickLookThumbnailing. Linux and
//! Windows use pure Rust (`image`, `ab_glyph`, `ttf-parser`, `flate2`) plus optional system
//! tools (`pdftoppm`, `mutool`, `pdftotext`, `ffprobe`, `ffmpeg`). ZIP central directories are
//! parsed in pure Rust with entry, depth, ratio, and decompression caps.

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

mod cache;
mod dispatch;
mod font;
mod font_draw;
mod fs_guard;
mod headers;
mod language;
mod linux;
mod linux_cache;
mod lru;
#[cfg(target_os = "macos")]
mod macos;
mod media;
mod media_cmd;
mod office_md;
mod office_xml;
mod office_zip;
mod pdf_text;
#[cfg(test)]
mod platform_tests;
mod raster;
mod routes;
#[cfg(test)]
mod tests_1;
#[cfg(test)]
mod tests_2;
#[cfg(test)]
mod tests_hardening;
#[cfg(test)]
mod tests_support;
mod text;
mod windows;
#[cfg(target_os = "windows")]
mod windows_com;
mod zip_item;
mod zip_list;

pub(crate) use cache::{mix_preview_hash, preview_cache_dir_fingerprint};
pub(crate) use fs_guard::verify_preview_target;
pub(crate) use lru::{PreviewCacheKey, lookup_cached_preview, store_cached_preview};
pub(crate) use routes::{
    os_linux_extensions, os_macos_extensions, os_windows_extensions, portable_extensions,
    render_core, render_os_linux, render_os_macos, render_os_windows, render_portable,
};
pub(crate) use text::format_byte_size;

use cache::*;
#[allow(unused_imports)]
use dispatch::*;
use font::*;
use font_draw::*;
use fs_guard::*;
use headers::*;
use language::*;
use media::*;
use media_cmd::*;
use office_md::*;
use office_xml::*;
use office_zip::*;
use pdf_text::*;
use raster::*;
use routes::*;
use text::*;
use zip_list::*;

const MAX_ARCHIVE_ENTRIES: usize = 60;
const EOCD_SCAN: u64 = 64 * 1024 + 22;
const MAX_CENTRAL_DIRECTORY: u64 = 4 * 1024 * 1024;
const MAX_PARSED_ZIP_ENTRIES: usize = 4_096;
const MAX_DIRECT_IMAGE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 64_000_000;
const MAX_IMAGE_EDGE: u32 = 16_384;
const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OFFICE_ARCHIVE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_OFFICE_XML_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_OFFICE_TOTAL_DECOMPRESSED: u64 = 8 * 1024 * 1024;
const MAX_OFFICE_ENTRIES: usize = 2_000;
const MAX_OFFICE_MARKDOWN: usize = 16 * 1024;
const MAX_PDF_BYTES: u64 = 256 * 1024 * 1024;
const ZIP_BOMB_UNCOMPRESSED: u64 = 64 * 1024 * 1024;
const ZIP_BOMB_ABSOLUTE: u64 = 4 * 1024 * 1024 * 1024;
const ZIP_BOMB_RATIO: u64 = 100;
const RENDER_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(not(target_os = "macos"))]
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const SVG_PREFIX: usize = 16 * 1024;
const PREVIEW_EDGE: u32 = 1024;
const FONT_CARD_WIDTH: u32 = 1024;
const FONT_CARD_HEIGHT: u32 = 720;
