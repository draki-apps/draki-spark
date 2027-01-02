use std::io::Read;
use std::path::Path;

use ab_glyph::{Font, ScaleFont};

use super::fs_guard::open_regular_file;
use super::*;

pub(super) struct FontMeta {
    pub(super) family: String,
    pub(super) style: String,
    pub(super) glyphs: u16,
    pub(super) units_per_em: u16,
    pub(super) variable: bool,
    pub(super) format: &'static str,
}

pub(super) fn preview_font(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> Option<FilePreview> {
    let ext = extension(path);
    if total_bytes > MAX_FONT_BYTES {
        return Some(oversize_font_preview(display_path, name, ext, total_bytes));
    }
    let (file, meta) = open_regular_file(path).ok()?;
    let actual_len = meta.len().max(total_bytes);
    if actual_len > MAX_FONT_BYTES {
        return Some(oversize_font_preview(display_path, name, ext, actual_len));
    }
    let mut bytes = Vec::with_capacity(meta.len().min(MAX_FONT_BYTES) as usize);
    file.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_FONT_BYTES {
        return Some(oversize_font_preview(
            display_path,
            name,
            ext,
            bytes.len() as u64,
        ));
    }
    let face = ttf_parser::Face::parse(&bytes, 0).ok()?;
    let meta = font_meta(&face, path, &ext);
    let summary = font_summary(&meta, actual_len);
    let markdown = font_markdown(&meta, actual_len);
    let Some(image) = cached_render(path, 0, || render_font_card(&bytes, &meta)) else {
        return Some(FilePreview {
            path: display_path,
            name,
            kind: "binary".to_string(),
            language: ext,
            summary,
            markdown,
            ..FilePreview::default()
        });
    };
    let (width, height) =
        png_file_dimensions(&image).unwrap_or((FONT_CARD_WIDTH, FONT_CARD_HEIGHT));
    Some(FilePreview {
        path: display_path,
        name,
        kind: "image".to_string(),
        language: ext,
        summary,
        markdown,
        image_path: image.to_string_lossy().into_owned(),
        width,
        height,
        ..FilePreview::default()
    })
}

fn oversize_font_preview(
    display_path: String,
    name: String,
    ext: String,
    total_bytes: u64,
) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "binary".to_string(),
        language: ext,
        summary: format!(
            "TrueType/OpenType Font · too large for inline preview · {}",
            format_byte_size(total_bytes)
        ),
        ..FilePreview::default()
    }
}

pub(super) fn font_meta(face: &ttf_parser::Face<'_>, path: &Path, ext: &str) -> FontMeta {
    let stem = path
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("Font")
        .to_string();
    let family = font_name(face, 16)
        .or_else(|| font_name(face, 1))
        .unwrap_or(stem);
    let style = font_name(face, 17)
        .or_else(|| font_name(face, 2))
        .unwrap_or_else(|| "Regular".to_string());
    FontMeta {
        family,
        style,
        glyphs: face.number_of_glyphs(),
        units_per_em: face.units_per_em(),
        variable: face.is_variable(),
        format: match ext {
            "otf" => "OpenType",
            "ttc" => "TrueType Collection",
            _ => "TrueType",
        },
    }
}

pub(super) fn font_name(face: &ttf_parser::Face<'_>, id: u16) -> Option<String> {
    let mut fallback = None;
    for record in face.names() {
        if record.name_id != id {
            continue;
        }
        let value = clean_name(&record.to_string()?);
        if value.is_empty() {
            continue;
        }
        let english = matches!(
            (record.platform_id, record.language_id),
            (ttf_parser::PlatformId::Windows, 0x0409) | (ttf_parser::PlatformId::Macintosh, 0)
        );
        if english {
            return Some(value);
        }
        if fallback.is_none() {
            fallback = Some(value);
        }
    }
    fallback
}

pub(super) fn clean_name(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn font_summary(meta: &FontMeta, total_bytes: u64) -> String {
    let identity = format!("{} {}", meta.family, meta.style);
    let identity = identity.split_whitespace().collect::<Vec<_>>().join(" ");
    format!(
        "TrueType/OpenType Font · {identity} · {} glyphs · {}",
        meta.glyphs,
        format_byte_size(total_bytes)
    )
}

pub(super) fn font_markdown(meta: &FontMeta, total_bytes: u64) -> String {
    let variable = if meta.variable { "yes" } else { "no" };
    format!(
        "# {}\n\n- **Style:** {}\n- **Glyphs:** {}\n- **Units per em:** {}\n- **Variable:** {variable}\n- **Format:** {}\n- **Size:** {}\n",
        meta.family,
        meta.style,
        meta.glyphs,
        meta.units_per_em,
        meta.format,
        format_byte_size(total_bytes)
    )
}

pub(super) fn render_font_card(bytes: &[u8], meta: &FontMeta) -> Option<Vec<u8>> {
    let font = ab_glyph::FontRef::try_from_slice(bytes).ok()?;
    let mut canvas = image::RgbaImage::from_pixel(
        FONT_CARD_WIDTH,
        FONT_CARD_HEIGHT,
        image::Rgba([0xF8, 0xFA, 0xFC, 0xFF]),
    );
    let margin = 64.0f32;
    let max_x = FONT_CARD_WIDTH as f32 - margin;
    let mut top = 58.0f32;
    let header = if meta.family.is_empty() {
        "Font Specimen".to_string()
    } else {
        meta.family.clone()
    };
    if glyph_coverage(&font, &header) >= 0.5 {
        let mut size = 44.0f32;
        while size > 20.0 && text_width(&font, &header, size) > max_x - margin {
            size -= 2.0;
        }
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        draw_font_text(&mut canvas, &font, &header, margin, baseline, size, INK);
        top = baseline - scaled.descent() + 18.0;
    } else {
        draw_bitmap_text(
            &mut canvas,
            &header.to_uppercase(),
            margin as i32,
            top as i32,
            3,
            INK,
        );
        top += 7.0 * 3.0 + 18.0;
    }
    fill_rect(
        &mut canvas,
        margin as u32,
        top as u32,
        FONT_CARD_WIDTH - (margin as u32) * 2,
        3,
        ACCENT,
    );
    top += 24.0;
    let variable = if meta.variable { " · Variable" } else { "" };
    let meta_line = format!(
        "{} · {} glyphs · {} UPM{variable}",
        meta.style, meta.glyphs, meta.units_per_em
    );
    if glyph_coverage(&font, &meta_line) >= 0.75 {
        let size = 18.0f32;
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        draw_font_text(
            &mut canvas,
            &font,
            &meta_line,
            margin,
            baseline,
            size,
            MUTED,
        );
        top = baseline - scaled.descent() + 34.0;
    } else {
        draw_bitmap_text(&mut canvas, &meta_line, margin as i32, top as i32, 2, MUTED);
        top += 7.0 * 2.0 + 34.0;
    }
    let mut lines = vec![
        ("Aa Bb Cc Dd Ee Ff Gg 0123456789", 56.0f32),
        ("The quick brown fox jumps over the lazy dog.", 36.0),
        ("!@#$%^&*()_+-=[]{}|;:'\",.<>?/", 24.0),
        ("The quick brown fox jumps over the lazy dog.", 16.0),
    ];
    if font_has_cjk(&font) {
        lines.push(("永和九年，岁在癸丑 · 敏捷的棕色狐狸", 28.0));
    }
    for (text, size) in lines {
        let scaled = font.as_scaled(ab_glyph::PxScale::from(size));
        let baseline = top + scaled.ascent();
        if baseline > FONT_CARD_HEIGHT as f32 - 28.0 {
            break;
        }
        draw_font_text(&mut canvas, &font, text, margin, baseline, size, INK);
        top = baseline - scaled.descent() + 18.0;
    }
    encode_png(&image::DynamicImage::ImageRgba8(canvas))
}

pub(super) const INK: [u8; 4] = [0x0F, 0x17, 0x2A, 0xFF];
pub(super) const MUTED: [u8; 4] = [0x47, 0x55, 0x69, 0xFF];
pub(super) const ACCENT: [u8; 4] = [0x00, 0x6C, 0xEC, 0xFF];
