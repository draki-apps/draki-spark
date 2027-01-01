#![allow(unused_imports)]
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "macos")]
use crate::preview_path_page;

use super::format_byte_size;
use crate::{preview_path, preview_path_page_async};

#[cfg(target_os = "macos")]
use std::path::PathBuf;

use super::header_dimensions;

#[cfg(target_os = "macos")]
fn hold_preview_cache() -> (tempfile::TempDir, super::PreviewCacheDirGuard) {
    let root = tempfile::tempdir().expect("preview cache dir");
    let guard = super::PreviewCacheDirGuard::set(root.path().join("spark").join("previews"));
    (root, guard)
}

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn direct_png_preview_keeps_the_file_and_reads_pixels() {
    let root = tempfile::tempdir().unwrap();
    let png = root.path().join("frame.png");
    std::fs::write(&png, sample_png(32, 16)).unwrap();
    let preview = preview_path(&png);
    assert_eq!(preview.kind, "image");
    assert_eq!(preview.image_path, png.to_string_lossy());
    assert_eq!((preview.width, preview.height), (32, 16));
    assert!(preview.summary.starts_with("PNG image · 32 × 16 · "));
    assert_eq!(preview.page, 0);
    assert_eq!(preview.page_count, 0);
    assert_eq!(preview.duration_ms, 0);
    assert!(preview.entries.is_empty());
}

#[test]
fn raster_headers_report_size_without_a_full_decode() {
    let png = sample_png(32, 16);
    assert_eq!(header_dimensions(&png), Some((32, 16)));
    let jpeg = [
        0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x00, 0x10, 0x00, 0x20, 0x01, 0x01, 0x11, 0x00,
        0xff, 0xd9,
    ];
    assert_eq!(header_dimensions(&jpeg), Some((32, 16)));
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&2u16.to_le_bytes());
    gif.extend_from_slice(&3u16.to_le_bytes());
    assert_eq!(header_dimensions(&gif), Some((2, 3)));
    let mut bmp = vec![0_u8; 26];
    bmp[..2].copy_from_slice(b"BM");
    bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&8i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-4i32).to_le_bytes());
    assert_eq!(header_dimensions(&bmp), Some((8, 4)));
    let mut webp = b"RIFF".to_vec();
    webp.extend_from_slice(&32u32.to_le_bytes());
    webp.extend_from_slice(b"WEBPVP8X");
    webp.extend_from_slice(&10u32.to_le_bytes());
    webp.extend_from_slice(&[0, 0, 0, 0, 31, 0, 0, 15, 0, 0]);
    assert_eq!(header_dimensions(&webp), Some((32, 16)));
}

#[test]
fn decoded_ico_tiff_and_tga_previews_render_to_png_with_trimmed_image_features() {
    let root = tempfile::tempdir().unwrap();
    let src = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        4,
        3,
        image::Rgba([0x12, 0x78, 0xDE, 0xFF]),
    ));
    for (name, fmt) in [
        ("app.ico", image::ImageFormat::Ico),
        ("scan.tiff", image::ImageFormat::Tiff),
        ("sprite.tga", image::ImageFormat::Tga),
    ] {
        let path = root.path().join(name);
        src.save_with_format(&path, fmt).unwrap();
        let png = super::decode_image_png(&path).unwrap_or_else(|| panic!("decode {name}"));
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{name}");
        assert_eq!(header_dimensions(&png), Some((4, 3)), "{name}");
    }
}

#[test]
fn legacy_preview_json_defaults_the_new_fields() {
    let json = r#"{"path":"a","name":"b","kind":"code","language":"rust","summary":"s","markdown":"m","entries":[],"truncated":false}"#;
    let preview: crate::FilePreview = serde_json::from_str(json).unwrap();
    assert_eq!(preview.image_path, "");
    assert_eq!(preview.width, 0);
    assert_eq!(preview.height, 0);
    assert_eq!(preview.page, 0);
    assert_eq!(preview.page_count, 0);
    assert_eq!(preview.duration_ms, 0);
    assert_eq!(preview.kind, "code");
}

#[tokio::test]
async fn cancelled_page_preview_returns_none() {
    let root = tempfile::tempdir().unwrap();
    let png = root.path().join("frame.png");
    std::fs::write(&png, sample_png(2, 2)).unwrap();
    let cancel = CancellationToken::new();
    let preview = preview_path_page_async(png.clone(), 1, cancel)
        .await
        .expect("png preview");
    assert_eq!(preview.width, 2);
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert!(preview_path_page_async(png, 1, cancel).await.is_none());
}

#[test]
fn zip_preview_lists_utf8_names_and_rejects_other_archives() {
    let root = tempfile::tempdir().unwrap();
    let plan = "计划内容".as_bytes();
    let readme = b"hello";
    let nested = b"a";
    let zip_bytes = build_zip(&[
        Stored {
            name: "中文文档/",
            data: b"",
            encrypted: false,
        },
        Stored {
            name: "中文文档/项目计划.txt",
            data: plan,
            encrypted: false,
        },
        Stored {
            name: "readme.txt",
            data: readme,
            encrypted: false,
        },
        Stored {
            name: "notes/a.txt",
            data: nested,
            encrypted: false,
        },
    ]);
    let zip_path = root.path().join("docs.zip");
    std::fs::write(&zip_path, &zip_bytes).unwrap();
    let preview = preview_path(&zip_path);
    assert_eq!(preview.kind, "archive");
    assert_eq!(preview.language, "zip");
    assert!(!preview.truncated);
    assert_eq!(preview.page, 0);
    let names: Vec<_> = preview
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["notes", "中文文档", "a.txt", "readme.txt", "项目计划.txt"]
    );
    assert!(preview.entries[0].is_dir && preview.entries[1].is_dir);
    assert_eq!(preview.entries[1].meta, "Folder");
    assert_eq!(preview.entries[4].path, "中文文档/项目计划.txt");
    assert_eq!(preview.entries[4].meta, format_byte_size(plan.len() as u64));
    assert_eq!(preview.entries[2].path, "notes/a.txt");
    let uncompressed = (plan.len() + readme.len() + nested.len()) as u64;
    assert_eq!(
        preview.summary,
        format!(
            "5 items · {} uncompressed · {} archive",
            format_byte_size(uncompressed),
            format_byte_size(zip_bytes.len() as u64)
        )
    );

    let names: Vec<String> = (0..61)
        .map(|index| format!("item-{index:02}.txt"))
        .collect();
    let many: Vec<Stored<'_>> = names
        .iter()
        .map(|name| Stored {
            name,
            data: b"x",
            encrypted: false,
        })
        .collect();
    let many_path = root.path().join("many.zip");
    std::fs::write(&many_path, build_zip(&many)).unwrap();
    let many_preview = preview_path(&many_path);
    assert_eq!(many_preview.kind, "archive");
    assert!(many_preview.truncated);
    assert_eq!(many_preview.entries.len(), 60);
    assert_eq!(many_preview.entries[0].name, "item-00.txt");
    assert!(
        many_preview
            .entries
            .iter()
            .all(|entry| entry.name != "item-60.txt")
    );
    assert!(many_preview.summary.starts_with("61 items · "));

    let bad = root.path().join("broken.zip");
    std::fs::write(&bad, b"PK\x03\x04not-a-zip").unwrap();
    let bad_preview = preview_path(&bad);
    assert_eq!(bad_preview.kind, "binary");
    assert!(bad_preview.summary.starts_with("Binary file"));

    let encrypted = root.path().join("secret.zip");
    std::fs::write(
        &encrypted,
        build_zip(&[Stored {
            name: "secret.txt",
            data: b"hidden",
            encrypted: true,
        }]),
    )
    .unwrap();
    assert_eq!(preview_path(&encrypted).kind, "binary");

    for name in ["notes.tar", "notes.tar.gz", "notes.tgz"] {
        let archive = root.path().join(name);
        std::fs::write(&archive, &zip_bytes).unwrap();
        assert_ne!(preview_path(&archive).kind, "archive", "{name}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn pdf_pages_render_distinct_cached_pngs() {
    let root = tempfile::tempdir().unwrap();
    let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
    let pdf = root.path().join("two-pages.pdf");
    std::fs::write(&pdf, two_page_pdf()).unwrap();
    let first = preview_path_page(&pdf, 1);
    assert_eq!(first.kind, "pdf", "{}", first.summary);
    assert_eq!(first.page, 1);
    assert_eq!(first.page_count, 2);
    assert!(first.summary.starts_with("PDF document · Page 1 / 2 · "));
    let first_bytes = std::fs::read(&first.image_path).expect("page 1 png");
    assert!(first_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(first.width > 0 && first.height > 0);
    assert!(first.image_path.contains("/spark/previews/"));

    let second = preview_path_page(&pdf, 2);
    assert_eq!(second.page, 2);
    assert_eq!(second.page_count, 2);
    assert_ne!(second.image_path, first.image_path);
    let second_bytes = std::fs::read(&second.image_path).expect("page 2 png");
    assert!(second_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_ne!(first_bytes, second_bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn quicklook_renders_svg_or_rtf_and_hits_the_cache() {
    let root = tempfile::tempdir().unwrap();
    let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
    let svg = root.path().join("mark.svg");
    std::fs::write(
        &svg,
        br#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="64" height="40" viewBox="0 0 64 40">
  <rect width="64" height="40" fill="orange"/>
  <circle cx="20" cy="20" r="10" fill="navy"/>
</svg>"#,
    )
    .unwrap();
    let rtf = root.path().join("note.rtf");
    std::fs::write(
        &rtf,
        br#"{\rtf1\ansi\deff0{\fonttbl{\f0 Helvetica;}}\f0\fs48 Hello Spark preview\par}"#,
    )
    .unwrap();
    let rendered = cache_hit_preview(&svg, "image") || cache_hit_preview(&rtf, "quicklook");
    assert!(rendered, "Quick Look should render an SVG or RTF thumbnail");
}

#[cfg(target_os = "macos")]
#[test]
fn wav_preview_reads_duration_from_avfoundation() {
    let root = tempfile::tempdir().unwrap();
    let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
    let wav = root.path().join("tone.wav");
    std::fs::write(&wav, wav_silence(8_000, 1)).unwrap();
    let preview = preview_path(&wav);
    assert_eq!(preview.kind, "audio", "{}", preview.summary);
    assert!(preview.summary.starts_with("WAV audio · "));
    assert!(
        (900..1_100).contains(&preview.duration_ms),
        "duration {} summary {}",
        preview.duration_ms,
        preview.summary
    );
}
