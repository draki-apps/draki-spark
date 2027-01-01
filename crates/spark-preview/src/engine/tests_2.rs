#![allow(unused_imports)]
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "macos")]
use crate::preview_path_page;

use super::format_byte_size;
use crate::{preview_path, preview_path_page_async};

#[cfg(target_os = "macos")]
use std::path::PathBuf;

use super::header_dimensions;

fn hold_preview_cache() -> (tempfile::TempDir, super::PreviewCacheDirGuard) {
    let root = tempfile::tempdir().expect("preview cache dir");
    let guard = super::PreviewCacheDirGuard::set(root.path().join("spark").join("previews"));
    (root, guard)
}

#[allow(unused_imports)]
use super::tests_support::*;

#[test]
fn zip_bomb_ratio_is_flagged_and_entry_cap_stays_bounded() {
    let root = tempfile::tempdir().unwrap();
    let bomb = root.path().join("bomb.zip");
    std::fs::write(
        &bomb,
        build_claimed_zip(&[Claimed {
            name: "notes.txt",
            data: b"x",
            method: 0,
            compressed_size: 1024,
            uncompressed_size: 80 * 1024 * 1024,
            zip64_uncompressed: None,
        }]),
    )
    .unwrap();
    let preview = preview_path(&bomb);
    assert_eq!(preview.kind, "archive", "{}", preview.summary);
    assert!(
        preview.summary.contains("Suspected ZIP bomb"),
        "{}",
        preview.summary
    );
    assert!(preview.summary.contains("ratio "), "{}", preview.summary);
    assert_eq!(preview.entries.len(), 1);

    let huge = root.path().join("huge.zip");
    std::fs::write(
        &huge,
        build_claimed_zip(&[Claimed {
            name: "big.bin",
            data: b"x",
            method: 0,
            compressed_size: 1024 * 1024,
            uncompressed_size: u32::MAX,
            zip64_uncompressed: Some(5 * 1024 * 1024 * 1024),
        }]),
    )
    .unwrap();
    let huge_preview = preview_path(&huge);
    assert!(
        huge_preview.summary.contains("Suspected ZIP bomb"),
        "{}",
        huge_preview.summary
    );

    let names: Vec<String> = (0..4_097).map(|index| format!("f{index:04}.txt")).collect();
    let many: Vec<Stored<'_>> = names
        .iter()
        .map(|name| Stored {
            name,
            data: b"",
            encrypted: false,
        })
        .collect();
    let capped_path = root.path().join("capped.zip");
    std::fs::write(&capped_path, build_zip(&many)).unwrap();
    let capped = preview_path(&capped_path);
    assert_eq!(capped.kind, "archive", "{}", capped.summary);
    assert!(
        capped.summary.contains("4,096+ items"),
        "{}",
        capped.summary
    );
    assert_eq!(capped.entries.len(), 60);
    assert!(capped.truncated);
}

#[test]
fn image_pixel_bomb_is_rejected_without_a_full_decode() {
    let root = tempfile::tempdir().unwrap();
    let png = root.path().join("pixel-bomb.png");
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&20_000u32.to_be_bytes());
    ihdr.extend_from_slice(&20_000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    push_chunk(&mut bytes, b"IHDR", &ihdr);
    std::fs::write(&png, &bytes).unwrap();
    assert!(std::fs::metadata(&png).unwrap().len() < 1024);
    let preview = preview_path(&png);
    assert_eq!(preview.kind, "binary", "{}", preview.summary);
    assert!(preview.image_path.is_empty(), "{}", preview.image_path);
    assert!(
        preview
            .summary
            .contains("Image too large for inline preview (20000×20000"),
        "{}",
        preview.summary
    );
}

#[test]
fn docx_text_extracts_and_deflate_bomb_is_capped() {
    let root = tempfile::tempdir().unwrap();
    let xml = br#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
<w:p><w:r><w:t>Hello Spark</w:t></w:r></w:p>
<w:p><w:r><w:t>Second &amp; line</w:t></w:r></w:p>
  </w:body>
</w:document>"#;
    let docx = root.path().join("note.docx");
    std::fs::write(
        &docx,
        build_zip(&[Stored {
            name: "word/document.xml",
            data: xml,
            encrypted: false,
        }]),
    )
    .unwrap();
    let (markdown, truncated) = super::extract_office_markdown(&docx, "docx").expect("docx");
    assert!(!truncated);
    assert!(markdown.contains("Hello Spark"), "{markdown}");
    assert!(markdown.contains("Second & line"), "{markdown}");

    let inflated = vec![0_u8; super::MAX_OFFICE_XML_ENTRY_BYTES as usize + 64 * 1024];
    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut encoder, &inflated).unwrap();
    let compressed = encoder.finish().unwrap();
    assert!(compressed.len() < 128 * 1024, "{}", compressed.len());
    let cursor = std::io::Cursor::new(compressed.clone());
    let decoder = flate2::read::DeflateDecoder::new(cursor);
    assert!(
        super::read_capped_bytes(decoder, super::MAX_OFFICE_XML_ENTRY_BYTES).is_err(),
        "Read::take must stop the deflate expansion"
    );
    let bomb = root.path().join("bomb.docx");
    std::fs::write(
        &bomb,
        build_claimed_zip(&[Claimed {
            name: "word/document.xml",
            data: &compressed,
            method: 8,
            compressed_size: u32::try_from(compressed.len()).unwrap(),
            uncompressed_size: 64,
            zip64_uncompressed: None,
        }]),
    )
    .unwrap();
    assert!(super::extract_office_markdown(&bomb, "docx").is_err());

    let chapter = br#"<?xml version="1.0" encoding="UTF-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><body>
  <h1>Chapter One</h1>
  <p>Once upon a time.</p>
</body></html>"#;
    let epub = root.path().join("book.epub");
    std::fs::write(
        &epub,
        build_zip(&[
            Stored {
                name: "META-INF/container.xml",
                data: b"<container/>",
                encrypted: false,
            },
            Stored {
                name: "OEBPS/chapter1.xhtml",
                data: chapter,
                encrypted: false,
            },
        ]),
    )
    .unwrap();
    let (epub_md, epub_truncated) = super::extract_office_markdown(&epub, "epub").expect("epub");
    assert!(!epub_truncated);
    assert!(epub_md.contains("## Chapter One"), "{epub_md}");
    assert!(epub_md.contains("Once upon a time"), "{epub_md}");
}

#[test]
fn svg_viewbox_and_wav_header_parse() {
    let view = br#"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 40"></svg>"#;
    assert_eq!(super::svg_dimensions(view), Some((64, 40)));
    let sized = br#"<svg width="100px" height="20px" viewBox="0 0 1 1">"#;
    assert_eq!(super::svg_dimensions(sized), Some((100, 20)));
    let mixed = br#"<svg width="100%" height="40" viewBox="0 0 80 20">"#;
    assert_eq!(super::svg_dimensions(mixed), Some((80, 20)));
    assert_eq!(super::wav_duration_ms(&wav_silence(8_000, 2)), Some(2_000));

    let root = tempfile::tempdir().unwrap();
    let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
    let svg = root.path().join("mark.svg");
    std::fs::write(&svg, view).unwrap();
    let preview = preview_path(&svg);
    assert_eq!(preview.kind, "image", "{}", preview.summary);
    assert!(preview.summary.contains("SVG"), "{}", preview.summary);
    assert!(preview.summary.contains("64"), "{}", preview.summary);
    if preview.image_path == svg.to_string_lossy() {
        assert_eq!((preview.width, preview.height), (64, 40));
    } else {
        assert!(
            preview.image_path.contains("/spark/previews/"),
            "{}",
            preview.image_path
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn font_specimen_renders_a_system_font() {
    let (_preview_cache, _preview_cache_guard) = hold_preview_cache();
    let candidates = [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/Library/Fonts/Arial.ttf",
    ];
    let Some(path) = candidates
        .iter()
        .map(std::path::PathBuf::from)
        .find(|path| path.is_file())
    else {
        return;
    };
    if let Ok(cache) = super::cache_path(&path, 0) {
        let _ = std::fs::remove_file(cache);
    }
    let bytes = std::fs::read(&path).unwrap();
    let face = ttf_parser::Face::parse(&bytes, 0).unwrap();
    let preview = preview_path(&path);
    assert_eq!(preview.kind, "image", "{}", preview.summary);
    assert!(
        preview.summary.starts_with("TrueType/OpenType Font · "),
        "{}",
        preview.summary
    );
    assert!(
        preview
            .summary
            .contains(&format!("{} glyphs", face.number_of_glyphs())),
        "{}",
        preview.summary
    );
    assert!(
        preview
            .summary
            .contains(&format_byte_size(bytes.len() as u64)),
        "{}",
        preview.summary
    );
    assert!(
        preview.markdown.contains("Units per em"),
        "{}",
        preview.markdown
    );
    assert!(
        preview
            .markdown
            .contains(&format!("**Glyphs:** {}", face.number_of_glyphs())),
        "{}",
        preview.markdown
    );
    assert_eq!((preview.width, preview.height), (1024, 720));
    assert!(
        preview.image_path.contains("/spark/previews/"),
        "{}",
        preview.image_path
    );
    let png = std::fs::read(&preview.image_path).expect("specimen png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let rendered = image::open(&preview.image_path).unwrap().into_rgba8();
    let ink = rendered
        .pixels()
        .filter(|pixel| pixel[0] < 240 || pixel[1] < 240 || pixel[2] < 240)
        .count();
    assert!(ink > 200, "specimen drew {ink} ink pixels");
    let again = preview_path(&path);
    assert_eq!(again.image_path, preview.image_path);
}
