use std::io::BufReader;
use std::path::Path;

use super::fs_guard::open_regular_file;
use super::*;

pub(super) fn image_is_inline_safe(total_bytes: u64, width: u32, height: u32) -> bool {
    if total_bytes > MAX_DIRECT_IMAGE_BYTES {
        return false;
    }
    if width == 0 || height == 0 {
        return true;
    }
    if width > MAX_IMAGE_EDGE || height > MAX_IMAGE_EDGE {
        return false;
    }
    match u64::from(width).checked_mul(u64::from(height)) {
        Some(pixels) => pixels <= MAX_IMAGE_PIXELS,
        None => false,
    }
}

pub(super) fn image_too_large(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    width: u32,
    height: u32,
) -> FilePreview {
    let size = format_byte_size(total_bytes);
    let detail = if width > 0 && height > 0 {
        format!("{width}×{height}, {size}")
    } else {
        format!("unknown, {size}")
    };
    FilePreview {
        path: display_path,
        name,
        kind: "binary".to_string(),
        language: extension(path),
        summary: format!("Image too large for inline preview ({detail})"),
        ..FilePreview::default()
    }
}

pub(super) fn preview_decoded_image(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
    label: &str,
) -> Option<FilePreview> {
    let (width, height) = image_pixel_size(path).unwrap_or((0, 0));
    if !image_is_inline_safe(total_bytes, width, height) {
        return Some(image_too_large(
            path,
            display_path,
            name,
            total_bytes,
            width,
            height,
        ));
    }
    if width == 0 || height == 0 {
        return None;
    }
    #[cfg(target_os = "macos")]
    if let Some(image) = cached_render(path, 0, || platform_quicklook(path)) {
        let (thumb_w, thumb_h) = png_file_dimensions(&image).unwrap_or((width, height));
        return Some(image_file_preview(
            display_path,
            name,
            extension(path),
            image_summary(label, width, height, total_bytes),
            image.to_string_lossy().into_owned(),
            thumb_w,
            thumb_h,
        ));
    }
    let rendered = cached_render(path, 0, || decode_image_png(path))?;
    let (thumb_w, thumb_h) = png_file_dimensions(&rendered).unwrap_or((width, height));
    Some(image_file_preview(
        display_path,
        name,
        extension(path),
        image_summary(label, width, height, total_bytes),
        rendered.to_string_lossy().into_owned(),
        thumb_w,
        thumb_h,
    ))
}

pub(super) fn decode_image_png(path: &Path) -> Option<Vec<u8>> {
    let (file, meta) = open_regular_file(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_DIRECT_IMAGE_BYTES {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_EDGE);
    limits.max_image_height = Some(MAX_IMAGE_EDGE);
    limits.max_alloc = Some(256 * 1024 * 1024);

    let mut reader = if let Ok(fmt) = image::ImageFormat::from_path(path) {
        image::ImageReader::with_format(BufReader::new(file), fmt)
    } else {
        image::ImageReader::new(BufReader::new(file))
            .with_guessed_format()
            .ok()?
    };
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    let fitted = fit_preview_edge(decoded);
    encode_png(&fitted)
}

pub(super) fn fit_preview_edge(image: image::DynamicImage) -> image::DynamicImage {
    let width = image.width();
    let height = image.height();
    let edge = width.max(height);
    if edge <= PREVIEW_EDGE {
        return image;
    }
    let scale = f64::from(PREVIEW_EDGE) / f64::from(edge);
    let target_w = (f64::from(width) * scale)
        .round()
        .clamp(1.0, f64::from(PREVIEW_EDGE)) as u32;
    let target_h = (f64::from(height) * scale)
        .round()
        .clamp(1.0, f64::from(PREVIEW_EDGE)) as u32;
    image.resize(target_w, target_h, image::imageops::FilterType::Triangle)
}

pub(super) fn encode_png(image: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    image.write_to(&mut cursor, image::ImageFormat::Png).ok()?;
    Some(cursor.into_inner())
}

pub(super) fn image_file_preview(
    display_path: String,
    name: String,
    language: String,
    summary: String,
    image_path: String,
    width: u32,
    height: u32,
) -> FilePreview {
    FilePreview {
        path: display_path,
        name,
        kind: "image".to_string(),
        language,
        summary,
        image_path,
        width,
        height,
        ..FilePreview::default()
    }
}

pub(super) fn preview_svg(
    path: &Path,
    display_path: String,
    name: String,
    total_bytes: u64,
) -> Option<FilePreview> {
    let prefix = read_prefix(path, SVG_PREFIX)?;
    let prefix_text = super::text::decode_preview_utf8(&prefix, prefix.len() == SVG_PREFIX);
    svg_tag_body(prefix_text.as_ref())?;
    let (width, height) = svg_dimensions(prefix_text.as_bytes()).unwrap_or((0, 0));
    if !image_is_inline_safe(total_bytes, width, height) {
        return Some(image_too_large(
            path,
            display_path,
            name,
            total_bytes,
            width,
            height,
        ));
    }
    if let Some(image) = cached_render(path, 0, || platform_quicklook(path)) {
        let (thumb_w, thumb_h) = png_file_dimensions(&image).unwrap_or((width, height));
        return Some(image_file_preview(
            display_path,
            name,
            "svg".to_string(),
            image_summary("SVG", width, height, total_bytes),
            image.to_string_lossy().into_owned(),
            thumb_w,
            thumb_h,
        ));
    }
    Some(image_file_preview(
        display_path.clone(),
        name,
        "svg".to_string(),
        image_summary("SVG", width, height, total_bytes),
        display_path,
        width,
        height,
    ))
}

pub(super) fn svg_dimensions(data: &[u8]) -> Option<(u32, u32)> {
    let text = std::str::from_utf8(data).ok()?;
    let tag = svg_tag_body(text)?;
    let width = svg_attr(&tag, "width").and_then(parse_svg_length);
    let height = svg_attr(&tag, "height").and_then(parse_svg_length);
    if let (Some(width), Some(height)) = (width, height) {
        return positive_size(width, height);
    }
    svg_attr(&tag, "viewbox").and_then(parse_view_box)
}

pub(super) fn svg_tag_body(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut offset = 0usize;
    while let Some(relative) = lower[offset..].find("<svg") {
        let index = offset + relative;
        let after = index + 4;
        let boundary = lower.as_bytes().get(after).copied().unwrap_or(b' ');
        if boundary.is_ascii_alphanumeric()
            || boundary == b':'
            || boundary == b'-'
            || boundary == b'_'
        {
            offset = after;
            continue;
        }
        let end_relative = lower[after..].find('>')?;
        return Some(text[index + 4..after + end_relative].to_string());
    }
    None
}

pub(super) fn svg_attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let key = name.to_ascii_lowercase();
    let mut search_from = 0usize;
    while search_from < lower.len() {
        let relative = lower[search_from..].find(&key)?;
        let index = search_from + relative;
        let before = if index == 0 {
            b' '
        } else {
            lower.as_bytes()[index - 1]
        };
        let after_name = index + key.len();
        let next = lower.as_bytes().get(after_name).copied().unwrap_or(0);
        if (before.is_ascii_whitespace() || before == b'<') && next == b'=' {
            return unquote_attr(&tag[after_name + 1..]);
        }
        search_from = after_name.max(search_from + 1);
    }
    None
}

pub(super) fn unquote_attr(value: &str) -> Option<&str> {
    let value = value.trim_start();
    let mut chars = value.chars();
    let first = chars.next()?;
    if first == '"' || first == '\'' {
        let rest = &value[first.len_utf8()..];
        let end = rest.find(first)?;
        Some(&rest[..end])
    } else {
        let end = value
            .find(|ch: char| ch.is_ascii_whitespace() || ch == '/' || ch == '>')
            .unwrap_or(value.len());
        (!value[..end].is_empty()).then_some(&value[..end])
    }
}

pub(super) fn parse_svg_length(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('%') {
        return None;
    }
    let raw = raw.strip_suffix("px").unwrap_or(raw).trim();
    if raw
        .chars()
        .any(|ch| !(ch.is_ascii_digit() || ch == '.' || ch == '+' || ch == '-'))
    {
        return None;
    }
    let value: f64 = raw.parse().ok()?;
    if !value.is_finite() || value <= 0.0 || value >= f64::from(u32::MAX) {
        return None;
    }
    let rounded = value.round();
    if rounded < 1.0 {
        return None;
    }
    u32::try_from(rounded as u64).ok()
}

pub(super) fn parse_view_box(raw: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = raw
        .split(|ch: char| ch.is_whitespace() || ch == ',' || ch == ';')
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 4 {
        return None;
    }
    positive_size(parse_svg_length(parts[2])?, parse_svg_length(parts[3])?)
}
