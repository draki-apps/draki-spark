//! Image operations and their result-row copy.

use std::path::{Path, PathBuf};

use image::{Rgb, RgbImage, imageops::FilterType};
use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, Scorer, action_exec, action_reveal};

pub const MAX_BATCH_IMAGES: usize = 64;
const RESIZE_MAX_EDGE: u32 = 1920;
const JPEG_QUALITY: u8 = 85;
const JPEG_REQUANT_QUALITY: u8 = 90;
const RED_DOMINANCE_THRESHOLD: u8 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanMode {
    ColorEnhanced,
    BlackAndWhite,
    CleanNoRedSeal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageOperation {
    ScanColor,
    ScanBw,
    ScanNoRed,
    ToJpeg,
    ToWebp,
    ToPng,
    Resize1920,
    StripExif,
    ToPdf,
}

impl ImageOperation {
    pub fn from_action(action: &str) -> Option<Self> {
        Some(match action {
            "scan_color" => Self::ScanColor,
            "scan_bw" => Self::ScanBw,
            "scan_no_red" => Self::ScanNoRed,
            "to_jpeg" => Self::ToJpeg,
            "to_webp" => Self::ToWebp,
            "to_png" => Self::ToPng,
            "resize_1920" => Self::Resize1920,
            "strip_exif" => Self::StripExif,
            "to_pdf" => Self::ToPdf,
            _ => return None,
        })
    }

    pub fn action_id(self) -> &'static str {
        match self {
            Self::ScanColor => "scan_color",
            Self::ScanBw => "scan_bw",
            Self::ScanNoRed => "scan_no_red",
            Self::ToJpeg => "to_jpeg",
            Self::ToWebp => "to_webp",
            Self::ToPng => "to_png",
            Self::Resize1920 => "resize_1920",
            Self::StripExif => "strip_exif",
            Self::ToPdf => "to_pdf",
        }
    }

    fn score(self) -> i64 {
        match self {
            Self::ScanColor => 900,
            Self::ScanBw => 880,
            Self::ScanNoRed => 860,
            Self::ToPdf => 840,
            Self::ToJpeg => 700,
            Self::ToWebp => 680,
            Self::ToPng => 660,
            Self::Resize1920 => 640,
            Self::StripExif => 620,
        }
    }

    fn badge(self) -> &'static str {
        match self {
            Self::ScanColor => "Scan",
            Self::ScanBw => "B&W",
            Self::ScanNoRed => "No Red",
            Self::ToJpeg => "JPEG",
            Self::ToWebp => "WebP",
            Self::ToPng => "PNG",
            Self::Resize1920 => "1920",
            Self::StripExif => "EXIF",
            Self::ToPdf => "PDF",
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            Self::ScanColor => "scan document color enhanced dewarp 扫描 扫描件 彩色",
            Self::ScanBw => "scan document black white bw crisp dewarp 扫描 扫描件 黑白",
            Self::ScanNoRed => {
                "scan document clean red seal seals stamp dewarp 扫描 扫描件 红章 去红章"
            }
            Self::ToJpeg => "convert jpg jpeg 图片转",
            Self::ToWebp => "convert webp lossless 图片转",
            Self::ToPng => "convert png 图片转",
            Self::Resize1920 => "resize scale 1920 1920px shrink 缩放 尺寸",
            Self::StripExif => "strip exif gps metadata privacy 隐私 元数据",
            Self::ToPdf => "convert merge export pdf 转pdf 图片转 图片转pdf 合并pdf",
        }
    }

    fn title(self, count: usize) -> String {
        match self {
            Self::ScanColor => "Turn into Scanned Document (Color Enhanced)".into(),
            Self::ScanBw => "Turn into Scanned Document (Crisp B&W)".into(),
            Self::ScanNoRed => "Turn into Scanned Document (Clean Red Seals)".into(),
            Self::ToJpeg => "Convert to JPEG (85% · Strips EXIF/GPS)".into(),
            Self::ToWebp => "Convert to WebP (Lossless · Strips EXIF/GPS)".into(),
            Self::ToPng => "Convert to PNG (Strips EXIF/GPS)".into(),
            Self::Resize1920 => "Resize to 1920px Max Edge (Strips EXIF/GPS)".into(),
            Self::StripExif => "Strip EXIF / GPS Privacy Metadata".into(),
            Self::ToPdf if count <= 1 => "Convert Image to PDF".into(),
            Self::ToPdf => format!("Merge {count} Images to PDF"),
        }
    }

    pub fn all() -> [Self; 9] {
        [
            Self::ScanColor,
            Self::ScanBw,
            Self::ScanNoRed,
            Self::ToJpeg,
            Self::ToWebp,
            Self::ToPng,
            Self::Resize1920,
            Self::StripExif,
            Self::ToPdf,
        ]
    }

    pub fn output_extension(self, source: &Path) -> &'static str {
        match self {
            Self::ScanColor | Self::ScanBw | Self::ScanNoRed | Self::ToJpeg => "jpg",
            Self::ToWebp => "webp",
            Self::ToPng | Self::ToPdf => {
                if self == Self::ToPdf {
                    "pdf"
                } else {
                    "png"
                }
            }
            Self::Resize1920 | Self::StripExif => match extension_of(source) {
                Some("jpg" | "jpeg") => "jpg",
                Some("webp") => "webp",
                _ => "png",
            },
        }
    }

    pub fn jpeg_quality(self) -> u8 {
        match self {
            Self::StripExif | Self::Resize1920 => JPEG_REQUANT_QUALITY,
            _ => JPEG_QUALITY,
        }
    }

    pub fn render(self, image: RgbImage) -> RgbImage {
        match self {
            Self::ScanColor => scan_document(&image, ScanMode::ColorEnhanced),
            Self::ScanBw => scan_document(&image, ScanMode::BlackAndWhite),
            Self::ScanNoRed => scan_document(&image, ScanMode::CleanNoRedSeal),
            Self::Resize1920 => scaled_max_edge(&image, RESIZE_MAX_EDGE),
            _ => image,
        }
    }
}

pub fn items_for_query(paths: &[PathBuf], query: &str) -> Vec<ResultItem> {
    let trimmed = query.trim();
    let mut scorer = Scorer::new(trimmed);
    let payload = paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let path_str = paths.first().map(|path| path.display().to_string());
    let subtitle = format!("{} image(s)", paths.len());
    let mut items = Vec::with_capacity(ImageOperation::all().len());
    for operation in ImageOperation::all() {
        let title = operation.title(paths.len());
        let Some(match_score) = scorer.score(&[
            title.as_str(),
            operation.badge(),
            operation.action_id(),
            operation.keywords(),
        ]) else {
            continue;
        };
        let score = if trimmed.is_empty() {
            operation.score()
        } else {
            operation.score() + match_score * 10
        };
        items.push(ResultItem {
            id: format!("image-tools:{}", operation.action_id()),
            title,
            subtitle: subtitle.clone(),
            icon_key: "image".into(),
            badge: Some(operation.badge().into()),
            path: path_str.clone(),
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: ItemAction {
                id: operation.action_id().into(),
                label: "Apply".into(),
                shortcut_hint: "↩".into(),
                icon_key: Some("image".into()),
                kind: ActionKind::PluginExecute,
                target: payload.clone(),
                app_name: None,
            },
            secondary_actions: path_str
                .as_ref()
                .map(|path| vec![action_reveal("reveal", path.clone())])
                .unwrap_or_default(),
            control: None,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    items
}

pub fn empty_state_item(slug: &str, title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: format!("image-tools:{slug}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "image".into(),
        badge: Some("Image".into()),
        path: None,
        preview_text: Some(format!("### {title}\n\n{subtitle}")),
        autocomplete: None,
        score: 1,
        primary_action: action_exec("hint", "Hint", String::new()),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub fn is_image_path(path: &Path) -> bool {
    extension_of(path).is_some()
}

fn extension_of(path: &Path) -> Option<&'static str> {
    let ext = path.extension().and_then(|ext| ext.to_str())?;
    if ext.eq_ignore_ascii_case("png") {
        Some("png")
    } else if ext.eq_ignore_ascii_case("jpg") {
        Some("jpg")
    } else if ext.eq_ignore_ascii_case("jpeg") {
        Some("jpeg")
    } else if ext.eq_ignore_ascii_case("webp") {
        Some("webp")
    } else {
        None
    }
}

pub fn scan_document(src: &RgbImage, mode: ScanMode) -> RgbImage {
    let mut image = src.clone();
    if mode == ScanMode::CleanNoRedSeal {
        suppress_red_seals_in_place(&mut image);
    }
    paper_tone_in_place(&mut image);
    if mode == ScanMode::BlackAndWhite {
        to_bw_in_place(&mut image);
    }
    image
}

fn suppress_red_seals_in_place(out: &mut RgbImage) {
    for pixel in out.pixels_mut() {
        let [red, green, blue] = pixel.0;
        let redness = red.saturating_sub(green.max(blue));
        if redness > RED_DOMINANCE_THRESHOLD {
            let value = red.saturating_add(redness);
            *pixel = Rgb([value, value, value]);
        }
    }
}

fn paper_tone_in_place(out: &mut RgbImage) {
    for pixel in out.pixels_mut() {
        let [red, green, blue] = pixel.0;
        *pixel = Rgb([tone(red), tone(green), tone(blue)]);
    }
}

fn tone(value: u8) -> u8 {
    let scaled = (f32::from(value) - 12.0) / 220.0;
    (scaled.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn to_bw_in_place(out: &mut RgbImage) {
    for pixel in out.pixels_mut() {
        let [red, green, blue] = pixel.0;
        let luma =
            ((u16::from(red) * 77 + u16::from(green) * 150 + u16::from(blue) * 29) / 256) as u8;
        let value = if luma > 160 { 255 } else { 0 };
        *pixel = Rgb([value, value, value]);
    }
}

fn scaled_max_edge(image: &RgbImage, max_edge: u32) -> RgbImage {
    let width = image.width();
    let height = image.height();
    let edge = width.max(height);
    if edge <= max_edge || edge == 0 {
        return image.clone();
    }
    let width = (u64::from(width) * u64::from(max_edge) / u64::from(edge)).max(1) as u32;
    let height = (u64::from(height) * u64::from(max_edge) / u64::from(edge)).max(1) as u32;
    image::imageops::resize(image, width, height, FilterType::Lanczos3)
}

pub fn encode_image(image: &RgbImage, extension: &str, quality: u8) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    match extension {
        "jpg" | "jpeg" => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
            .encode_image(image)
            .map_err(|err| format!("encode jpeg: {err}"))?,
        "webp" => {
            use image::ImageEncoder;
            image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
                .write_image(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|err| format!("encode webp: {err}"))?;
        }
        "png" => {
            use image::ImageEncoder;
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .map_err(|err| format!("encode png: {err}"))?;
        }
        other => return Err(format!("unsupported output format {other}")),
    }
    Ok(bytes)
}
