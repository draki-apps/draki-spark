//! Pure-Rust document scanner, batch image converter, and multi-image PDF builder.
//!
//! Perspective warp, illumination cleanup, EXIF stripping, and PDF 1.4 export stay inside
//! this crate: no platform binaries, no overwrite of existing files, and no decode of
//! images that fail the size or megapixel guards.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use image::imageops::FilterType;
use image::{ImageEncoder, Rgb, RgbImage};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "image-tools",
    name: "Image & Scan Studio",
    description: "Turn photos into flat scanned documents, convert/compress images & merge images to PDF",
    trigger: "img",
    icon_key: "image",
    accent_hex: "#EC4899",
    category: "Files",
    placeholder: "Scan document, convert PNG/JPG/WebP, strip EXIF, or merge to PDF",
    debounce_ms: 20,
};

pub const MAX_INPUT_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_INPUT_PIXELS: u64 = 64_000_000;
pub const MAX_BATCH_IMAGES: usize = 64;

const DETECT_MAX_EDGE: u32 = 400;
const PDF_MAX_EDGE: u32 = 2400;
const RESIZE_MAX_EDGE: u32 = 1920;
const JPEG_QUALITY: u8 = 85;
const JPEG_REQUANT_QUALITY: u8 = 90;
const RED_DOMINANCE_THRESHOLD: u8 = 14;
const PDF_MARGIN_PT: f64 = 36.0;

const KEYWORDS: &[&str] = &[
    "scan",
    "扫描件",
    "转扫描件",
    "整形",
    "拉直",
    "deskew",
    "pdf",
    "多图转pdf",
    "图片转pdf",
    "jpg",
    "jpeg",
    "png",
    "webp",
    "exif",
    "压图",
    "压缩图片",
    "resize",
    "缩放",
    "去exif",
];

const OPERATIONS: [ImageOperation; 9] = [
    ImageOperation::ScanColor,
    ImageOperation::ScanBw,
    ImageOperation::ScanNoRed,
    ImageOperation::ToJpeg,
    ImageOperation::ToWebp,
    ImageOperation::ToPng,
    ImageOperation::Resize1920,
    ImageOperation::StripExif,
    ImageOperation::ToPdf,
];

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
    fn from_action(action: &str) -> Option<Self> {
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

    fn action_id(self) -> &'static str {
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

    fn base_score(self) -> i64 {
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

    fn title(self, count: usize) -> String {
        match self {
            Self::ScanColor => "Turn into Scanned Document (Color Enhanced)".to_owned(),
            Self::ScanBw => "Turn into Scanned Document (Crisp B&W)".to_owned(),
            Self::ScanNoRed => "Turn into Scanned Document (Clean Red Seals)".to_owned(),
            Self::ToJpeg => "Convert to JPEG (85% · Strips EXIF/GPS)".to_owned(),
            Self::ToWebp => "Convert to WebP (Lossless/Compact · Strips EXIF/GPS)".to_owned(),
            Self::ToPng => "Convert to PNG (Strips EXIF/GPS)".to_owned(),
            Self::Resize1920 => "Resize to 1920px Max Edge (Strips EXIF/GPS)".to_owned(),
            Self::StripExif => "Strip EXIF / GPS Privacy Metadata".to_owned(),
            Self::ToPdf if count <= 1 => "Convert Image to PDF".to_owned(),
            Self::ToPdf => format!("Merge {count} Images to PDF"),
        }
    }

    fn match_fields(self) -> [&'static str; 5] {
        match self {
            Self::ScanColor => ["scan", "扫描件", "转扫描件", "deskew", "整形"],
            Self::ScanBw => ["scan", "扫描件", "黑白", "bw", "拉直"],
            Self::ScanNoRed => ["scan", "红章", "印章", "扫描件", "deskew"],
            Self::ToJpeg => ["jpg", "jpeg", "exif", "压缩图片", "压图"],
            Self::ToWebp => ["webp", "exif", "压缩图片", "压图", "convert"],
            Self::ToPng => ["png", "exif", "去exif", "convert", "image"],
            Self::Resize1920 => ["resize", "缩放", "1920", "压图", "exif"],
            Self::StripExif => ["exif", "去exif", "gps", "privacy", "strip"],
            Self::ToPdf => ["pdf", "多图转pdf", "图片转pdf", "merge", "scan"],
        }
    }
}

#[derive(Clone)]
pub struct ImageToolsPlugin {
    state: Arc<ImageToolsState>,
}

struct ImageToolsState {
    active_dir: Mutex<Option<PathBuf>>,
    selected_files: Mutex<Vec<PathBuf>>,
}

impl ImageToolsPlugin {
    pub fn new() -> Self {
        Self {
            state: Arc::new(ImageToolsState {
                active_dir: Mutex::new(None),
                selected_files: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        *util::lock(&self.state.active_dir) = active_dir;
        *util::lock(&self.state.selected_files) = selected_files;
    }

    pub fn matches_global_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() || !contains_image_keyword(query) {
            return false;
        }
        let selected = util::lock(&self.state.selected_files);
        if selected.iter().any(|path| is_image_path(path)) {
            return true;
        }
        has_explicit_image_path(query)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let trigger = util::normalized_trigger(ctx);
        let triggered = trigger.is_some_and(|value| value.eq_ignore_ascii_case(META.trigger));
        if trigger.is_some() && !triggered {
            return Vec::new();
        }
        let text = util::search_text(ctx);
        if !triggered && !self.matches_global_query(text) {
            return Vec::new();
        }
        let selected = util::lock(&self.state.selected_files).clone();
        let active = util::lock(&self.state.active_dir).clone();
        items_for_query(text, &selected, active.as_deref(), ctx.limit)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id == "hint" {
            return Ok(util::outcome(
                "Select images, then scan, convert, or merge them to PDF.",
                false,
            ));
        }
        let operation = ImageOperation::from_action(action_id)
            .ok_or_else(|| anyhow::anyhow!("unsupported image action `{action_id}`"))?;
        let job: ImageJobPayload = serde_json::from_str(payload).context("image action payload")?;
        let paths: Vec<PathBuf> = job.paths.iter().map(PathBuf::from).collect();
        let directory = PathBuf::from(&job.directory);
        let cancel_work = cancel.clone();
        let produced = util::blocking(cancel, move || {
            process_images(operation, &paths, &directory, &cancel_work)
        })
        .await
        .ok_or_else(|| anyhow::anyhow!("cancelled"))?;
        let produced = produced?;
        Ok(util::outcome(success_toast(operation, &produced), true))
    }
}

impl BuiltinPlugin for ImageToolsPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct ImageJobPayload {
    paths: Vec<String>,
    directory: String,
}

enum ImageSet {
    Empty,
    TooMany(usize),
    Ready(Vec<PathBuf>),
}

fn items_for_query(
    query: &str,
    selected: &[PathBuf],
    active_dir: Option<&Path>,
    limit: usize,
) -> Vec<SearchItem> {
    match collect_images(selected, query) {
        ImageSet::Empty => vec![hint_item(
            "image-tools:hint:empty",
            "Select images or provide a path",
            "Choose a PNG, JPG, WebP, or other image, then scan, convert, or merge to PDF",
        )],
        ImageSet::TooMany(count) => vec![hint_item(
            "image-tools:hint:too-many",
            "Too many images",
            &format!(
                "{count} images selected. This studio processes at most {MAX_BATCH_IMAGES} at once."
            ),
        )],
        ImageSet::Ready(images) => {
            let directory = choose_directory(active_dir, &images);
            let mut scorer = util::Scorer::new(query);
            let mut items = Vec::with_capacity(OPERATIONS.len());
            for operation in OPERATIONS {
                let title = operation.title(images.len());
                let fields = operation.match_fields();
                let field_refs = fields.as_slice();
                let extra = scorer.score(field_refs).unwrap_or(0);
                items.push(action_item(
                    operation,
                    &title,
                    &images,
                    &directory,
                    operation.base_score().saturating_add(extra),
                ));
            }
            util::finalize(items, limit)
        }
    }
}

fn action_item(
    operation: ImageOperation,
    title: &str,
    images: &[PathBuf],
    directory: &Path,
    score: i64,
) -> SearchItem {
    let directory_text = directory.display().to_string();
    let payload = serde_json::to_string(&ImageJobPayload {
        paths: images
            .iter()
            .map(|path| path.display().to_string())
            .collect(),
        directory: directory_text.clone(),
    })
    .unwrap_or_default();
    util::draft_item(ItemDraft {
        id: format!("image-tools:{}", operation.action_id()),
        title: title.to_owned(),
        subtitle: batch_subtitle(images.len(), directory),
        kind: ItemKind::File,
        icon_key: META.icon_key.to_owned(),
        path: Some(directory_text.clone()),
        preview_text: None,
        badge: Some(operation.badge().to_owned()),
        score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: operation.action_id().to_owned(),
            payload,
        },
        secondary: vec![util::named(
            "reveal",
            "Reveal in Folder",
            "",
            ItemAction::RevealInFinder {
                path: directory_text,
            },
        )],
    })
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Image".to_owned()),
        score: 1,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: "hint".to_owned(),
            payload: String::new(),
        },
        secondary: Vec::new(),
    })
}

fn batch_subtitle(count: usize, directory: &Path) -> String {
    let noun = if count == 1 { "image" } else { "images" };
    format!("{count} {noun} · {}", util::shorten_path(directory))
}

fn success_toast(operation: ImageOperation, outputs: &[PathBuf]) -> String {
    match outputs {
        [] => "No image was written".to_owned(),
        [only] => match operation {
            ImageOperation::ToPdf => format!("Created {}", file_name(only)),
            _ => format!("Saved {}", file_name(only)),
        },
        many => format!("Saved {} files", many.len()),
    }
}

pub fn process_images(
    operation: ImageOperation,
    paths: &[PathBuf],
    directory: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<PathBuf>> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    if paths.is_empty() {
        anyhow::bail!("no images selected");
    }
    if paths.len() > MAX_BATCH_IMAGES {
        anyhow::bail!("at most {MAX_BATCH_IMAGES} images can be processed at once");
    }
    std::fs::create_dir_all(directory)
        .with_context(|| format!("create {}", directory.display()))?;
    if operation == ImageOperation::ToPdf {
        let output = non_clobber_path(directory, "Images", "pdf");
        let _pages = images_to_pdf(paths, &output, cancel)?;
        return Ok(vec![output]);
    }
    let mut outputs = Vec::with_capacity(paths.len());
    for path in paths {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let loaded = load_image_limited(path)?;
        let rendered = render_for_operation(operation, loaded);
        let extension = output_extension(operation, path);
        let stem = output_stem(operation, path);
        let bytes = encode_image_bytes(&rendered, extension, jpeg_quality(operation))?;
        let output = non_clobber_path(directory, &stem, extension);
        write_new_file(&output, &bytes)?;
        outputs.push(output);
    }
    Ok(outputs)
}

pub fn images_to_pdf(
    paths: &[PathBuf],
    output: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<usize> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    if paths.is_empty() {
        anyhow::bail!("no images to merge");
    }
    if paths.len() > MAX_BATCH_IMAGES {
        anyhow::bail!("at most {MAX_BATCH_IMAGES} images can be merged at once");
    }
    if path_occupied(output) {
        anyhow::bail!("refusing to overwrite {}", output.display());
    }
    let mut pages = Vec::with_capacity(paths.len());
    for path in paths {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let loaded = load_image_limited(path)?;
        let fitted = scaled_max_edge(&loaded, PDF_MAX_EDGE, FilterType::Triangle);
        let jpeg = encode_image_bytes(&fitted, "jpg", JPEG_QUALITY)?;
        pages.push(PdfPage {
            width: fitted.width(),
            height: fitted.height(),
            jpeg,
        });
    }
    let bytes = build_pdf(&pages);
    write_new_file(output, &bytes)?;
    Ok(pages.len())
}

fn render_for_operation(operation: ImageOperation, image: RgbImage) -> RgbImage {
    match operation {
        ImageOperation::ScanColor => scan_document_image(&image, ScanMode::ColorEnhanced),
        ImageOperation::ScanBw => scan_document_image(&image, ScanMode::BlackAndWhite),
        ImageOperation::ScanNoRed => scan_document_image(&image, ScanMode::CleanNoRedSeal),
        ImageOperation::Resize1920 => {
            scaled_max_edge(&image, RESIZE_MAX_EDGE, FilterType::Lanczos3)
        }
        ImageOperation::ToJpeg
        | ImageOperation::ToWebp
        | ImageOperation::ToPng
        | ImageOperation::StripExif
        | ImageOperation::ToPdf => image,
    }
}

fn jpeg_quality(operation: ImageOperation) -> u8 {
    match operation {
        ImageOperation::StripExif | ImageOperation::Resize1920 => JPEG_REQUANT_QUALITY,
        _ => JPEG_QUALITY,
    }
}

fn output_extension(operation: ImageOperation, source: &Path) -> &'static str {
    match operation {
        ImageOperation::ScanColor
        | ImageOperation::ScanBw
        | ImageOperation::ScanNoRed
        | ImageOperation::ToJpeg => "jpg",
        ImageOperation::ToWebp => "webp",
        ImageOperation::ToPng => "png",
        ImageOperation::ToPdf => "pdf",
        ImageOperation::Resize1920 | ImageOperation::StripExif => {
            match image_extension(source).as_deref() {
                Some("jpg" | "jpeg") => "jpg",
                Some("webp") => "webp",
                _ => "png",
            }
        }
    }
}

fn output_stem(operation: ImageOperation, source: &Path) -> String {
    match operation {
        ImageOperation::ScanColor | ImageOperation::ScanBw | ImageOperation::ScanNoRed => {
            "doc_scan".to_owned()
        }
        ImageOperation::ToPdf => "Images".to_owned(),
        _ => file_stem(source),
    }
}

fn load_image_limited(path: &Path) -> anyhow::Result<RgbImage> {
    validate_image_input(path)?;
    let decoded = image::ImageReader::open(path)
        .with_context(|| format!("open {}", path.display()))?
        .with_guessed_format()
        .with_context(|| format!("guess format {}", path.display()))?
        .decode()
        .with_context(|| format!("decode {}", path.display()))?;
    Ok(decoded.to_rgb8())
}

fn validate_image_input(path: &Path) -> anyhow::Result<(u32, u32)> {
    let meta = std::fs::metadata(path).with_context(|| format!("stat {}", path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("{} is not a file", path.display());
    }
    if meta.len() > MAX_INPUT_IMAGE_BYTES {
        anyhow::bail!(
            "{} is {} bytes, over the 64 MiB input limit",
            path.display(),
            meta.len()
        );
    }
    let (width, height) = image::image_dimensions(path)
        .with_context(|| format!("read dimensions {}", path.display()))?;
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_INPUT_PIXELS {
        anyhow::bail!(
            "{} is {width}x{height} ({pixels} pixels), over the 64 megapixel limit",
            path.display()
        );
    }
    if width == 0 || height == 0 {
        anyhow::bail!("{} has empty dimensions", path.display());
    }
    Ok((width, height))
}

fn encode_image_bytes(
    image: &RgbImage,
    extension: &str,
    jpeg_quality: u8,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    match extension {
        "jpg" | "jpeg" => {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, jpeg_quality)
                .encode_image(image)
                .context("encode jpeg")?;
        }
        "webp" => {
            image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
                .write_image(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .context("encode webp")?;
        }
        "png" => {
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(
                    image.as_raw(),
                    image.width(),
                    image.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .context("encode png")?;
        }
        other => anyhow::bail!("unsupported output format {other}"),
    }
    Ok(bytes)
}

fn write_new_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if path_occupied(path) {
        anyhow::bail!("refusing to overwrite {}", path.display());
    }
    util::write_atomic(path, bytes)
}

pub fn non_clobber_path(directory: &Path, stem: &str, extension: &str) -> PathBuf {
    let extension = extension.trim_start_matches('.');
    let stem = if stem.trim().is_empty() {
        "image"
    } else {
        stem
    };
    let first = directory.join(format!("{stem}.{extension}"));
    if !path_occupied(&first) {
        return first;
    }
    let mut index = 2u32;
    loop {
        let candidate = directory.join(format!("{stem} ({index}).{extension}"));
        if !path_occupied(&candidate) || index == u32::MAX {
            return candidate;
        }
        index += 1;
    }
}

fn path_occupied(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

pub fn scan_document_image(src: &RgbImage, mode: ScanMode) -> RgbImage {
    if src.width() == 0 || src.height() == 0 {
        return src.clone();
    }
    let rectified = rectify_document_quad(src);
    let normalized = normalize_illumination(&rectified);
    let toned = apply_paper_tone(&normalized);
    match mode {
        ScanMode::ColorEnhanced => toned,
        ScanMode::BlackAndWhite => to_crisp_bw(&toned),
        ScanMode::CleanNoRedSeal => suppress_red_seals(&toned),
    }
}

pub fn rectify_document_quad(src: &RgbImage) -> RgbImage {
    let Some(corners) = detect_document_quad(src) else {
        return src.clone();
    };
    warp_quad(src, corners).unwrap_or_else(|| src.clone())
}

fn detect_document_quad(src: &RgbImage) -> Option<[(f64, f64); 4]> {
    let width = src.width();
    let height = src.height();
    if width < 24 || height < 24 {
        return None;
    }
    let small = scaled_max_edge(src, DETECT_MAX_EDGE, FilterType::Triangle);
    let plane = luma_plane(&small);
    let mut histogram = [0u32; 256];
    for value in &plane {
        histogram[*value as usize] += 1;
    }
    let threshold = otsu_threshold(&histogram);
    let bright: Vec<bool> = plane.iter().map(|value| *value > threshold).collect();
    let (foreground_mean, background_mean, dark_fraction) = mask_means(&plane, &bright)?;
    if foreground_mean < 165.0 || background_mean > 115.0 || !(0.08..0.90).contains(&dark_fraction)
    {
        return None;
    }
    let small_width = small.width() as usize;
    let small_height = small.height() as usize;
    if border_dark_fraction(&bright, small_width, small_height) < 0.58 {
        return None;
    }
    let component = largest_component(&bright, small_width, small_height);
    let component_count = component.iter().filter(|pixel| **pixel).count();
    if component_count < 32 {
        return None;
    }
    let corners = extreme_corners(&component, small_width, small_height)?;
    if !corners_are_distinct(corners) || !is_convex_quad(corners) {
        return None;
    }
    let area = polygon_area(corners);
    let frame = (small_width * small_height) as f64;
    if frame <= 0.0 {
        return None;
    }
    let coverage = area / frame;
    if !(0.15..0.95).contains(&coverage) {
        return None;
    }
    let fill = component_count as f64 / area.max(1.0);
    if !(0.40..1.60).contains(&fill) {
        return None;
    }
    let top = distance(corners[0], corners[1]);
    let bottom = distance(corners[3], corners[2]);
    let left = distance(corners[0], corners[3]);
    let right = distance(corners[1], corners[2]);
    let min_edge = (small_width.min(small_height) as f64) * 0.18;
    if top < min_edge || bottom < min_edge || left < min_edge || right < min_edge {
        return None;
    }
    let width_balance = top.max(bottom) / top.min(bottom).max(1.0);
    let height_balance = left.max(right) / left.min(right).max(1.0);
    if width_balance > 2.4
        || height_balance > 2.4
        || !worth_rectifying(corners, small_width, small_height)
    {
        return None;
    }
    let scale_x = f64::from(width) / small_width as f64;
    let scale_y = f64::from(height) / small_height as f64;
    let max_x = f64::from(width.saturating_sub(1));
    let max_y = f64::from(height.saturating_sub(1));
    let mut mapped = [(0.0, 0.0); 4];
    for (index, corner) in corners.iter().enumerate() {
        let px = ((corner.0 + 0.5) * scale_x - 0.5).clamp(0.0, max_x);
        let py = ((corner.1 + 0.5) * scale_y - 0.5).clamp(0.0, max_y);
        mapped[index] = (px, py);
    }
    Some(mapped)
}

fn worth_rectifying(corners: [(f64, f64); 4], width: usize, height: usize) -> bool {
    let top = slope(corners[0], corners[1]);
    let bottom = slope(corners[3], corners[2]);
    let left = inverse_slope(corners[0], corners[3]);
    let right = inverse_slope(corners[1], corners[2]);
    let tilted = top > 0.06 || bottom > 0.06 || left > 0.06 || right > 0.06;
    let frame_w = width as f64;
    let frame_h = height as f64;
    let min_x = corners.iter().map(|point| point.0).fold(f64::MAX, f64::min);
    let max_x = corners.iter().map(|point| point.0).fold(f64::MIN, f64::max);
    let min_y = corners.iter().map(|point| point.1).fold(f64::MAX, f64::min);
    let max_y = corners.iter().map(|point| point.1).fold(f64::MIN, f64::max);
    let margin_x = min_x.min(frame_w - 1.0 - max_x);
    let margin_y = min_y.min(frame_h - 1.0 - max_y);
    let has_margin = margin_x > frame_w * 0.025 || margin_y > frame_h * 0.025;
    tilted || has_margin
}

fn slope(start: (f64, f64), end: (f64, f64)) -> f64 {
    (end.1 - start.1).abs() / (end.0 - start.0).abs().max(1.0)
}

fn inverse_slope(start: (f64, f64), end: (f64, f64)) -> f64 {
    (end.0 - start.0).abs() / (end.1 - start.1).abs().max(1.0)
}

fn warp_quad(src: &RgbImage, corners: [(f64, f64); 4]) -> Option<RgbImage> {
    let top = distance(corners[0], corners[1]);
    let bottom = distance(corners[3], corners[2]);
    let left = distance(corners[0], corners[3]);
    let right = distance(corners[1], corners[2]);
    let cap = f64::from(src.width())
        .hypot(f64::from(src.height()))
        .ceil()
        .max(8.0);
    let out_w = ((top + bottom) * 0.5).round().clamp(8.0, cap) as u32;
    let out_h = ((left + right) * 0.5).round().clamp(8.0, cap) as u32;
    let homography = destination_to_source_homography(corners, out_w, out_h)?;
    let dst = [
        (0.0, 0.0),
        (f64::from(out_w - 1), 0.0),
        (f64::from(out_w - 1), f64::from(out_h - 1)),
        (0.0, f64::from(out_h - 1)),
    ];
    for (index, corner) in corners.iter().enumerate() {
        let mapped = apply_homography(&homography, dst[index].0, dst[index].1)?;
        if (mapped.0 - corner.0).abs() > 1.5 || (mapped.1 - corner.1).abs() > 1.5 {
            return None;
        }
    }
    Some(warp_perspective_bilinear(src, &homography, out_w, out_h))
}

fn destination_to_source_homography(
    src_quad: [(f64, f64); 4],
    dst_width: u32,
    dst_height: u32,
) -> Option<[f64; 9]> {
    if dst_width < 2 || dst_height < 2 {
        return None;
    }
    let destination = [
        (0.0, 0.0),
        (f64::from(dst_width - 1), 0.0),
        (f64::from(dst_width - 1), f64::from(dst_height - 1)),
        (0.0, f64::from(dst_height - 1)),
    ];
    solve_homography(&destination, &src_quad)
}

fn solve_homography(from: &[(f64, f64); 4], to: &[(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut matrix = [[0.0; 9]; 8];
    for index in 0..4 {
        let (x_pos, y_pos) = from[index];
        let (dst_x, dst_y) = to[index];
        let row = index * 2;
        matrix[row] = [
            x_pos,
            y_pos,
            1.0,
            0.0,
            0.0,
            0.0,
            -x_pos * dst_x,
            -y_pos * dst_x,
            dst_x,
        ];
        matrix[row + 1] = [
            0.0,
            0.0,
            0.0,
            x_pos,
            y_pos,
            1.0,
            -x_pos * dst_y,
            -y_pos * dst_y,
            dst_y,
        ];
    }
    let solved = gauss_jordan(matrix)?;
    Some([
        solved[0], solved[1], solved[2], solved[3], solved[4], solved[5], solved[6], solved[7], 1.0,
    ])
}

fn gauss_jordan(mut matrix: [[f64; 9]; 8]) -> Option<[f64; 8]> {
    for col in 0..8 {
        let mut pivot = col;
        let mut best = matrix[col][col].abs();
        for (row, candidate) in matrix.iter().enumerate().skip(col + 1) {
            let value = candidate[col].abs();
            if value > best {
                best = value;
                pivot = row;
            }
        }
        if best < 1e-10 {
            return None;
        }
        if pivot != col {
            matrix.swap(pivot, col);
        }
        let diag = matrix[col][col];
        for value in matrix[col].iter_mut().skip(col) {
            *value /= diag;
        }
        for row in 0..8 {
            if row == col {
                continue;
            }
            let factor = matrix[row][col];
            if factor == 0.0 {
                continue;
            }
            for column in col..9 {
                matrix[row][column] -= factor * matrix[col][column];
            }
        }
    }
    Some(std::array::from_fn(|index| matrix[index][8]))
}

fn apply_homography(homography: &[f64; 9], x_pos: f64, y_pos: f64) -> Option<(f64, f64)> {
    let weight = homography[6] * x_pos + homography[7] * y_pos + homography[8];
    if weight.abs() < 1e-9 {
        return None;
    }
    let src_x = (homography[0] * x_pos + homography[1] * y_pos + homography[2]) / weight;
    let src_y = (homography[3] * x_pos + homography[4] * y_pos + homography[5]) / weight;
    Some((src_x, src_y))
}

fn warp_perspective_bilinear(
    src: &RgbImage,
    homography: &[f64; 9],
    width: u32,
    height: u32,
) -> RgbImage {
    let src_raw = src.as_raw();
    let src_w = src.width();
    let src_h = src.height();
    let mut raw_out = vec![0u8; width as usize * height as usize * 3];
    for py in 0..height {
        for px in 0..width {
            let Some((src_x, src_y)) = apply_homography(homography, f64::from(px), f64::from(py))
            else {
                continue;
            };
            let sample = sample_bilinear(src_raw, src_w, src_h, src_x, src_y);
            let index = ((py as usize * width as usize) + px as usize) * 3;
            raw_out[index..index + 3].copy_from_slice(&sample);
        }
    }
    RgbImage::from_raw(width, height, raw_out).unwrap_or_else(|| src.clone())
}

fn sample_bilinear(raw: &[u8], width: u32, height: u32, x_pos: f64, y_pos: f64) -> [u8; 3] {
    if width == 0 || height == 0 {
        return [0, 0, 0];
    }
    let x_pos = x_pos.clamp(0.0, f64::from(width - 1));
    let y_pos = y_pos.clamp(0.0, f64::from(height - 1));
    let x0 = x_pos.floor() as u32;
    let y0 = y_pos.floor() as u32;
    let x1 = (x0 + 1).min(width - 1);
    let y1 = (y0 + 1).min(height - 1);
    let fx = (x_pos - f64::from(x0)) as f32;
    let fy = (y_pos - f64::from(y0)) as f32;
    let p00 = pixel_at(raw, width, x0, y0);
    let p10 = pixel_at(raw, width, x1, y0);
    let p01 = pixel_at(raw, width, x0, y1);
    let p11 = pixel_at(raw, width, x1, y1);
    let mut sample = [0u8; 3];
    for channel in 0..3 {
        let top = p00[channel] as f32 * (1.0 - fx) + p10[channel] as f32 * fx;
        let bottom = p01[channel] as f32 * (1.0 - fx) + p11[channel] as f32 * fx;
        let value = top * (1.0 - fy) + bottom * fy;
        sample[channel] = value.round().clamp(0.0, 255.0) as u8;
    }
    sample
}

fn pixel_at(raw: &[u8], width: u32, x_pos: u32, y_pos: u32) -> [u8; 3] {
    let index = ((y_pos as usize * width as usize) + x_pos as usize) * 3;
    [raw[index], raw[index + 1], raw[index + 2]]
}

fn normalize_illumination(src: &RgbImage) -> RgbImage {
    let width = src.width();
    let height = src.height();
    if width == 0 || height == 0 {
        return src.clone();
    }
    let small_w = (width / 16).max(1);
    let small_h = (height / 16).max(1);
    let small = image::imageops::resize(src, small_w, small_h, FilterType::Triangle);
    let radius = (small_w.min(small_h) / 8).max(1);
    let blurred = box_blur(&small, radius);
    let background = image::imageops::resize(&blurred, width, height, FilterType::Triangle);
    let mut out = RgbImage::new(width, height);
    for py in 0..height {
        for px in 0..width {
            let sample = src.get_pixel(px, py).0;
            let bg = background.get_pixel(px, py).0;
            let mut next = [0u8; 3];
            for channel in 0..3 {
                let denom = (bg[channel] as f32).max(1.0);
                let value = sample[channel] as f32 * 255.0 / denom;
                next[channel] = value.round().clamp(0.0, 255.0) as u8;
            }
            out.put_pixel(px, py, Rgb(next));
        }
    }
    out
}

fn apply_paper_tone(src: &RgbImage) -> RgbImage {
    let mut histogram = [0u32; 256];
    for pixel in src.pixels() {
        let [red, green, blue] = pixel.0;
        histogram[luma(red, green, blue) as usize] += 1;
    }
    let dark_pct = percentile(&histogram, 0.04);
    let paper_pct = percentile(&histogram, 0.62);
    let black = if dark_pct < 90 {
        dark_pct as f32 * 0.45
    } else {
        0.0
    };
    let white = ((paper_pct as f32).clamp(150.0, 252.0) * 0.97).max(black + 8.0);
    let mut out = RgbImage::new(src.width(), src.height());
    for (px, py, pixel) in src.enumerate_pixels() {
        let [red, green, blue] = pixel.0;
        let y_val = luma(red, green, blue) as f32;
        let mapped = tone_curve(y_val, black, white);
        let gain = if y_val > 1.0 { mapped / y_val } else { 0.0 };
        let scale_channel =
            |channel: u8| -> u8 { (channel as f32 * gain).round().clamp(0.0, 255.0) as u8 };
        out.put_pixel(
            px,
            py,
            Rgb([
                scale_channel(red),
                scale_channel(green),
                scale_channel(blue),
            ]),
        );
    }
    out
}

fn tone_curve(value: f32, black: f32, white: f32) -> f32 {
    let span = (white - black).max(1.0);
    let t = ((value - black) / span).clamp(0.0, 1.0);
    let shaped = t.powf(1.2);
    if shaped >= 0.84 {
        let blend = ((shaped - 0.84) / 0.16).clamp(0.0, 1.0);
        let shoulder = blend * blend * (3.0 - 2.0 * blend);
        (0.945 + 0.055 * shoulder) * 255.0
    } else {
        shaped * (0.945 / 0.84) * 255.0
    }
}

fn to_crisp_bw(src: &RgbImage) -> RgbImage {
    let mut out = RgbImage::new(src.width(), src.height());
    for (px, py, pixel) in src.enumerate_pixels() {
        let [red, green, blue] = pixel.0;
        let y_val = luma(red, green, blue);
        let value = if y_val >= 176 {
            255
        } else {
            let scaled = (y_val as f32 / 176.0).powf(1.8);
            (scaled * 48.0).round() as u8
        };
        out.put_pixel(px, py, Rgb([value, value, value]));
    }
    out
}

fn suppress_red_seals(src: &RgbImage) -> RgbImage {
    let mut out = src.clone();
    for pixel in out.pixels_mut() {
        let [red, green, blue] = pixel.0;
        let redness = red.saturating_sub(green.max(blue));
        if redness > RED_DOMINANCE_THRESHOLD {
            let value = red.saturating_add(redness);
            *pixel = Rgb([value, value, value]);
        }
    }
    out
}

fn box_blur(src: &RgbImage, radius: u32) -> RgbImage {
    if radius == 0 {
        return src.clone();
    }
    let horizontal = blur_pass(src, radius, true);
    blur_pass(&horizontal, radius, false)
}

fn blur_pass(src: &RgbImage, radius: u32, horizontal: bool) -> RgbImage {
    let width = src.width();
    let height = src.height();
    let mut out = RgbImage::new(width, height);
    let rad = radius as i32;
    let window = radius * 2 + 1;
    for py in 0..height {
        for px in 0..width {
            let mut acc = [0u32; 3];
            for delta in -rad..=rad {
                let (sample_x, sample_y) = if horizontal {
                    let next = (px as i32 + delta).clamp(0, width as i32 - 1) as u32;
                    (next, py)
                } else {
                    let next = (py as i32 + delta).clamp(0, height as i32 - 1) as u32;
                    (px, next)
                };
                let pixel = src.get_pixel(sample_x, sample_y).0;
                acc[0] += u32::from(pixel[0]);
                acc[1] += u32::from(pixel[1]);
                acc[2] += u32::from(pixel[2]);
            }
            out.put_pixel(
                px,
                py,
                Rgb([
                    ((acc[0] + window / 2) / window) as u8,
                    ((acc[1] + window / 2) / window) as u8,
                    ((acc[2] + window / 2) / window) as u8,
                ]),
            );
        }
    }
    out
}

fn scaled_max_edge(image: &RgbImage, max_edge: u32, filter: FilterType) -> RgbImage {
    let width = image.width();
    let height = image.height();
    let longest = width.max(height);
    if max_edge == 0 || longest <= max_edge || width == 0 || height == 0 {
        return image.clone();
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let new_width = ((f64::from(width) * scale).round() as u32).max(1);
    let new_height = ((f64::from(height) * scale).round() as u32).max(1);
    image::imageops::resize(image, new_width, new_height, filter)
}

fn luma_plane(image: &RgbImage) -> Vec<u8> {
    image
        .as_raw()
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| luma(pixel[0], pixel[1], pixel[2]))
        .collect()
}

fn luma(red: u8, green: u8, blue: u8) -> u8 {
    ((77 * u32::from(red) + 150 * u32::from(green) + 29 * u32::from(blue)) >> 8) as u8
}

fn otsu_threshold(hist: &[u32; 256]) -> u8 {
    let total: u64 = hist.iter().map(|count| u64::from(*count)).sum();
    if total == 0 {
        return 128;
    }
    let mut sum_all = 0u64;
    for (bin, count) in hist.iter().enumerate() {
        sum_all += bin as u64 * u64::from(*count);
    }
    let mut weight_bg = 0u64;
    let mut sum_bg = 0u64;
    let mut best_var = -1.0;
    let mut best = 128u8;
    for (bin, count) in hist.iter().enumerate() {
        let count = u64::from(*count);
        weight_bg += count;
        if weight_bg == 0 {
            continue;
        }
        let weight_fg = total - weight_bg;
        if weight_fg == 0 {
            break;
        }
        sum_bg += bin as u64 * count;
        let mean_bg = sum_bg as f64 / weight_bg as f64;
        let mean_fg = (sum_all - sum_bg) as f64 / weight_fg as f64;
        let variance = weight_bg as f64 * weight_fg as f64 * (mean_bg - mean_fg).powi(2);
        if variance > best_var {
            best_var = variance;
            best = bin as u8;
        }
    }
    best
}

fn percentile(hist: &[u32; 256], quantile: f64) -> u8 {
    let total: u64 = hist.iter().map(|count| u64::from(*count)).sum();
    if total == 0 {
        return 0;
    }
    let target = ((total as f64) * quantile).ceil().max(1.0) as u64;
    let mut cumulative = 0u64;
    for (bin, count) in hist.iter().enumerate() {
        cumulative += u64::from(*count);
        if cumulative >= target {
            return bin as u8;
        }
    }
    255
}

fn mask_means(plane: &[u8], bright: &[bool]) -> Option<(f64, f64, f64)> {
    let mut foreground_sum = 0u64;
    let mut foreground_count = 0u64;
    let mut background_sum = 0u64;
    let mut background_count = 0u64;
    for (value, is_bright) in plane.iter().zip(bright.iter()) {
        if *is_bright {
            foreground_sum += u64::from(*value);
            foreground_count += 1;
        } else {
            background_sum += u64::from(*value);
            background_count += 1;
        }
    }
    if foreground_count == 0 || background_count == 0 {
        return None;
    }
    let total = foreground_count + background_count;
    Some((
        foreground_sum as f64 / foreground_count as f64,
        background_sum as f64 / background_count as f64,
        background_count as f64 / total as f64,
    ))
}

fn border_dark_fraction(bright: &[bool], width: usize, height: usize) -> f64 {
    if width == 0 || height == 0 {
        return 0.0;
    }
    let mut dark = 0usize;
    let mut total = 0usize;
    for px in 0..width {
        total += 1;
        if !bright[px] {
            dark += 1;
        }
        if height > 1 {
            total += 1;
            if !bright[(height - 1) * width + px] {
                dark += 1;
            }
        }
    }
    if height > 2 {
        for py in 1..height - 1 {
            total += 1;
            if !bright[py * width] {
                dark += 1;
            }
            if width > 1 {
                total += 1;
                if !bright[py * width + width - 1] {
                    dark += 1;
                }
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        dark as f64 / total as f64
    }
}

fn largest_component(bright: &[bool], width: usize, height: usize) -> Vec<bool> {
    let mut seen = vec![false; width.saturating_mul(height)];
    let mut best = Vec::new();
    let mut current = Vec::new();
    let mut queue = VecDeque::new();
    for index in 0..bright.len() {
        if !bright[index] || seen[index] {
            continue;
        }
        queue.push_back(index);
        seen[index] = true;
        current.clear();
        while let Some(cursor) = queue.pop_front() {
            current.push(cursor);
            let px = cursor % width;
            let py = cursor / width;
            let candidates = [
                px.checked_sub(1).map(|nx| (nx, py)),
                (px + 1 < width).then_some((px + 1, py)),
                py.checked_sub(1).map(|ny| (px, ny)),
                (py + 1 < height).then_some((px, py + 1)),
            ];
            for candidate in candidates.into_iter().flatten() {
                let (nx, ny) = candidate;
                let next = ny * width + nx;
                if bright[next] && !seen[next] {
                    seen[next] = true;
                    queue.push_back(next);
                }
            }
        }
        if current.len() > best.len() {
            best.clear();
            best.append(&mut current);
        }
    }
    let mut mask = vec![false; bright.len()];
    for index in best {
        mask[index] = true;
    }
    mask
}

fn extreme_corners(mask: &[bool], width: usize, height: usize) -> Option<[(f64, f64); 4]> {
    let mut top_left = None;
    let mut top_right = None;
    let mut bottom_right = None;
    let mut bottom_left = None;
    let mut best_sum_min = i32::MAX;
    let mut best_diff_max = i32::MIN;
    let mut best_sum_max = i32::MIN;
    let mut best_diff_min = i32::MAX;
    for py in 0..height {
        for px in 0..width {
            if !mask[py * width + px] {
                continue;
            }
            let sum = px as i32 + py as i32;
            let diff = px as i32 - py as i32;
            if sum < best_sum_min {
                best_sum_min = sum;
                top_left = Some((px, py));
            }
            if diff > best_diff_max {
                best_diff_max = diff;
                top_right = Some((px, py));
            }
            if sum > best_sum_max {
                best_sum_max = sum;
                bottom_right = Some((px, py));
            }
            if diff < best_diff_min {
                best_diff_min = diff;
                bottom_left = Some((px, py));
            }
        }
    }
    Some([
        (top_left?.0 as f64, top_left?.1 as f64),
        (top_right?.0 as f64, top_right?.1 as f64),
        (bottom_right?.0 as f64, bottom_right?.1 as f64),
        (bottom_left?.0 as f64, bottom_left?.1 as f64),
    ])
}

fn corners_are_distinct(corners: [(f64, f64); 4]) -> bool {
    for left in 0..4 {
        for right in (left + 1)..4 {
            if distance(corners[left], corners[right]) < 4.0 {
                return false;
            }
        }
    }
    true
}

fn is_convex_quad(corners: [(f64, f64); 4]) -> bool {
    let mut sign = 0.0;
    for index in 0..4 {
        let current = corners[index];
        let next = corners[(index + 1) % 4];
        let following = corners[(index + 2) % 4];
        let cross = (next.0 - current.0) * (following.1 - current.1)
            - (next.1 - current.1) * (following.0 - current.0);
        if cross.abs() < 1.0 {
            return false;
        }
        let next_sign = cross.signum();
        if sign == 0.0 {
            sign = next_sign;
        } else if next_sign != sign {
            return false;
        }
    }
    true
}

fn polygon_area(corners: [(f64, f64); 4]) -> f64 {
    let mut sum = 0.0;
    for index in 0..4 {
        let current = corners[index];
        let next = corners[(index + 1) % 4];
        sum += current.0 * next.1 - next.0 * current.1;
    }
    sum.abs() * 0.5
}

fn distance(start: (f64, f64), end: (f64, f64)) -> f64 {
    (start.0 - end.0).hypot(start.1 - end.1)
}

struct PdfPage {
    width: u32,
    height: u32,
    jpeg: Vec<u8>,
}

fn build_pdf(pages: &[PdfPage]) -> Vec<u8> {
    let mut objects = Vec::with_capacity(2 + pages.len() * 3);
    objects.push(dict_object(1, "<< /Type /Catalog /Pages 2 0 R >>"));
    let kids = (0..pages.len())
        .map(|index| format!("{} 0 R", 3 + index * 3))
        .collect::<Vec<_>>()
        .join(" ");
    objects.push(dict_object(
        2,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len()),
    ));
    for (index, page) in pages.iter().enumerate() {
        let page_id = 3 + index * 3;
        let content_id = page_id + 1;
        let image_id = page_id + 2;
        let (page_w, page_h, stream) = page_content(page);
        objects.push(dict_object(
            page_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_w} {page_h}] /Contents {content_id} 0 R /Resources << /XObject << /Im0 {image_id} 0 R >> >> >>"
            ),
        ));
        objects.push(stream_object(
            content_id,
            &format!("<< /Length {} >>", stream.len()),
            &stream,
        ));
        let image_dict = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>",
            page.width,
            page.height,
            page.jpeg.len()
        );
        objects.push(stream_object(image_id, &image_dict, &page.jpeg));
    }
    assemble_pdf(&objects)
}

fn page_content(page: &PdfPage) -> (i32, i32, Vec<u8>) {
    let (page_w, page_h) = if page.width > page.height {
        (842, 595)
    } else {
        (595, 842)
    };
    let (draw_w, draw_h, origin_x, origin_y) = fit_on_page(
        page.width,
        page.height,
        f64::from(page_w),
        f64::from(page_h),
    );
    let stream = format!(
        "q\n{} 0 0 {} {} {} cm\n/Im0 Do\nQ\n",
        format_pdf_number(draw_w),
        format_pdf_number(draw_h),
        format_pdf_number(origin_x),
        format_pdf_number(origin_y),
    );
    (page_w, page_h, stream.into_bytes())
}

fn fit_on_page(image_w: u32, image_h: u32, page_w: f64, page_h: f64) -> (f64, f64, f64, f64) {
    let avail_w = (page_w - PDF_MARGIN_PT * 2.0).max(1.0);
    let avail_h = (page_h - PDF_MARGIN_PT * 2.0).max(1.0);
    let scale = (avail_w / f64::from(image_w.max(1))).min(avail_h / f64::from(image_h.max(1)));
    let draw_w = f64::from(image_w.max(1)) * scale;
    let draw_h = f64::from(image_h.max(1)) * scale;
    let origin_x = (page_w - draw_w) / 2.0;
    let origin_y = (page_h - draw_h) / 2.0;
    (draw_w, draw_h, origin_x, origin_y)
}

fn format_pdf_number(value: f64) -> String {
    let scaled = (value * 100.0).round() as i64;
    let whole = scaled / 100;
    let frac = scaled.abs() % 100;
    if frac == 0 {
        format!("{whole}")
    } else if frac % 10 == 0 {
        format!("{whole}.{}", frac / 10)
    } else {
        format!("{whole}.{frac:02}")
    }
}

fn dict_object(id: usize, dict: &str) -> Vec<u8> {
    format!("{id} 0 obj\n{dict}\nendobj\n").into_bytes()
}

fn stream_object(id: usize, dict: &str, data: &[u8]) -> Vec<u8> {
    let mut body = format!("{id} 0 obj\n{dict}\nstream\n").into_bytes();
    body.extend_from_slice(data);
    body.extend_from_slice(b"\nendstream\nendobj\n");
    body
}

fn assemble_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for object in objects {
        offsets.push(buf.len());
        buf.extend_from_slice(object);
    }
    let xref_at = buf.len();
    let size = objects.len() + 1;
    buf.extend_from_slice(format!("xref\n0 {size}\n").as_bytes());
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        buf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    buf
}

fn collect_images(selected: &[PathBuf], query: &str) -> ImageSet {
    let explicit = explicit_image_paths(query);
    let source = if explicit.is_empty() {
        selected.to_vec()
    } else {
        explicit
    };
    let mut unique = Vec::new();
    for path in source {
        if !is_image_path(&path) {
            continue;
        }
        let expanded = expand_tilde(&path);
        if !unique
            .iter()
            .any(|existing: &PathBuf| existing == &expanded)
        {
            unique.push(expanded);
        }
    }
    if unique.len() > MAX_BATCH_IMAGES {
        ImageSet::TooMany(unique.len())
    } else if unique.is_empty() {
        ImageSet::Empty
    } else {
        ImageSet::Ready(unique)
    }
}

fn choose_directory(active_dir: Option<&Path>, images: &[PathBuf]) -> PathBuf {
    if let Some(dir) = active_dir
        && (dir.is_dir() || !dir.exists())
        && !dir.as_os_str().is_empty()
    {
        return dir.to_path_buf();
    }
    images
        .first()
        .map(|path| parent_dir(path))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn explicit_image_paths(query: &str) -> Vec<PathBuf> {
    tokenize(query)
        .into_iter()
        .filter_map(|token| {
            let cleaned = clean_token(&token);
            let path = PathBuf::from(cleaned);
            is_image_path(&path).then_some(path)
        })
        .collect()
}

fn has_explicit_image_path(query: &str) -> bool {
    !explicit_image_paths(query).is_empty()
}

fn contains_image_keyword(query: &str) -> bool {
    let folded = query.to_ascii_lowercase();
    KEYWORDS
        .iter()
        .any(|keyword| folded.contains(&keyword.to_ascii_lowercase()))
}

fn tokenize(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for ch in input.chars() {
        match quote {
            Some(active) if ch == active => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                quote = None;
            }
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                quote = Some(ch);
            }
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn clean_token(token: &str) -> &str {
    token.trim_matches(|ch: char| matches!(ch, ',' | ';' | ')' | '(' | '[' | ']' | '"' | '\''))
}

fn is_image_path(path: &Path) -> bool {
    image_extension(path).is_some()
}

fn image_extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.trim().to_ascii_lowercase();
    is_image_ext(&ext).then_some(ext)
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tiff" | "tif" | "gif"
    )
}

fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let Some(home) = dirs::home_dir() else {
        return path.to_path_buf();
    };
    if text == "~" {
        return home;
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return home.join(rest);
    }
    path.to_path_buf()
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.trim().is_empty())
        .unwrap_or_else(|| "image".to_owned())
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save_png(path: &Path, image: &RgbImage) {
        let bytes = encode_image_bytes(image, "png", JPEG_QUALITY).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn fill_quad(image: &mut RgbImage, corners: [(f64, f64); 4], color: [u8; 3]) {
        let (width, height) = image.dimensions();
        for py in 0..height {
            for px in 0..width {
                if point_in_quad(px as f64 + 0.5, py as f64 + 0.5, corners) {
                    image.put_pixel(px, py, Rgb(color));
                }
            }
        }
    }

    fn point_in_quad(x_pos: f64, y_pos: f64, corners: [(f64, f64); 4]) -> bool {
        let mut sign = 0.0;
        for index in 0..4 {
            let current = corners[index];
            let next = corners[(index + 1) % 4];
            let cross = (next.0 - current.0) * (y_pos - current.1)
                - (next.1 - current.1) * (x_pos - current.0);
            if cross.abs() < 1e-9 {
                continue;
            }
            let next_sign = cross.signum();
            if sign == 0.0 {
                sign = next_sign;
            } else if next_sign != sign {
                return false;
            }
        }
        true
    }

    fn craft_bmp(width: i32, height: i32) -> Vec<u8> {
        let mut data = Vec::with_capacity(54);
        data.extend_from_slice(b"BM");
        data.extend_from_slice(&54u32.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&54u32.to_le_bytes());
        data.extend_from_slice(&40u32.to_le_bytes());
        data.extend_from_slice(&width.to_le_bytes());
        data.extend_from_slice(&height.to_le_bytes());
        data.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(&24u16.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&0u32.to_le_bytes());
        data
    }

    fn white_ratio(image: &RgbImage, inset: u32) -> f64 {
        let width = image.width();
        let height = image.height();
        let x0 = inset.min(width / 2);
        let y0 = inset.min(height / 2);
        let x1 = width.saturating_sub(inset).max(x0 + 1);
        let y1 = height.saturating_sub(inset).max(y0 + 1);
        let mut white = 0usize;
        let mut total = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                total += 1;
                let pixel = image.get_pixel(px, py).0;
                if pixel[0] >= 245 && pixel[1] >= 245 && pixel[2] >= 245 {
                    white += 1;
                }
            }
        }
        white as f64 / total.max(1) as f64
    }

    #[test]
    fn homography_maps_destination_corners_onto_source_quad() {
        let src = [(12.0, 18.0), (140.0, 28.0), (128.0, 150.0), (4.0, 132.0)];
        let homography = destination_to_source_homography(src, 160, 120).unwrap();
        let dst = [(0.0, 0.0), (159.0, 0.0), (159.0, 119.0), (0.0, 119.0)];
        for (index, corner) in src.iter().enumerate() {
            let mapped = apply_homography(&homography, dst[index].0, dst[index].1).unwrap();
            assert!(
                (mapped.0 - corner.0).abs() < 1e-4 && (mapped.1 - corner.1).abs() < 1e-4,
                "corner {index} mapped to {mapped:?}, expected {corner:?}"
            );
        }
    }

    #[test]
    fn perspective_warp_straightens_tilted_white_quad() {
        let corners = [(50.0, 30.0), (190.0, 52.0), (176.0, 146.0), (38.0, 120.0)];
        let mut src = RgbImage::from_pixel(240, 180, Rgb([18, 20, 24]));
        fill_quad(&mut src, corners, [255, 255, 255]);
        let scanned = scan_document_image(&src, ScanMode::ColorEnhanced);
        let src_area = u64::from(src.width()) * u64::from(src.height());
        let out_area = u64::from(scanned.width()) * u64::from(scanned.height());
        assert!(
            out_area * 100 < src_area * 80,
            "expected the desk to be cropped, got {}x{} from {}x{}",
            scanned.width(),
            scanned.height(),
            src.width(),
            src.height()
        );
        let inset_x = scanned.width() / 8;
        let inset_y = scanned.height() / 8;
        let ratio = white_ratio(&scanned, inset_x.min(inset_y));
        assert!(
            ratio > 0.95,
            "flat page should be white, ratio {ratio} size {}x{}",
            scanned.width(),
            scanned.height()
        );
    }

    #[test]
    fn illumination_lifts_shadowed_paper_and_keeps_text_dark() {
        let mut src = RgbImage::new(96, 96);
        for py in 0..96 {
            for px in 0..96 {
                let shade = 150 + ((px * 60) / 95) as u8;
                src.put_pixel(px, py, Rgb([shade, shade, shade]));
            }
        }
        for py in 40..42 {
            for px in 40..42 {
                src.put_pixel(px, py, Rgb([8, 8, 8]));
            }
        }
        let scanned = scan_document_image(&src, ScanMode::ColorEnhanced);
        assert_eq!(scanned.dimensions(), src.dimensions());
        for (px, py) in [(1u32, 1u32), (94, 2), (4, 90), (90, 90)] {
            let pixel = scanned.get_pixel(px, py).0;
            assert!(
                pixel[0] >= 245 && pixel[1] >= 245 && pixel[2] >= 245,
                "paper at {px},{py} stayed {:?}",
                pixel
            );
        }
        for py in 40..42 {
            for px in 40..42 {
                let ink = luma(
                    scanned.get_pixel(px, py).0[0],
                    scanned.get_pixel(px, py).0[1],
                    scanned.get_pixel(px, py).0[2],
                );
                assert!(ink <= 60, "ink at {px},{py} lifted to {ink}");
            }
        }
    }

    #[test]
    fn red_seal_mode_cleans_red_ink_and_keeps_black() {
        let mut src = RgbImage::from_pixel(72, 72, Rgb([255, 255, 255]));
        for py in 8..16 {
            for px in 8..16 {
                src.put_pixel(px, py, Rgb([210, 40, 40]));
            }
        }
        for py in 40..48 {
            for px in 40..48 {
                src.put_pixel(px, py, Rgb([20, 20, 22]));
            }
        }
        let cleaned = scan_document_image(&src, ScanMode::CleanNoRedSeal);
        for py in 8..16 {
            for px in 8..16 {
                let pixel = cleaned.get_pixel(px, py).0;
                let spread = pixel[0].abs_diff(pixel[1]).max(pixel[1].abs_diff(pixel[2]));
                let ink = luma(pixel[0], pixel[1], pixel[2]);
                assert!(
                    spread <= 2,
                    "red seal stayed chromatic at {px},{py}: {pixel:?}"
                );
                assert!(ink >= 200, "red seal was not lifted at {px},{py}: {ink}");
            }
        }
        for py in 40..48 {
            for px in 40..48 {
                let ink = luma(
                    cleaned.get_pixel(px, py).0[0],
                    cleaned.get_pixel(px, py).0[1],
                    cleaned.get_pixel(px, py).0[2],
                );
                assert!(ink <= 60, "black ink was lifted to {ink}");
            }
        }
    }

    #[test]
    fn color_enhanced_preserves_red_ink() {
        let mut src = RgbImage::from_pixel(72, 72, Rgb([255, 255, 255]));
        src.put_pixel(12, 12, Rgb([210, 40, 40]));
        src.put_pixel(40, 40, Rgb([16, 16, 16]));
        let scanned = scan_document_image(&src, ScanMode::ColorEnhanced);
        let red = scanned.get_pixel(12, 12).0;
        assert!(
            red[0].saturating_sub(red[1].max(red[2])) > RED_DOMINANCE_THRESHOLD,
            "color ink was removed: {red:?}"
        );
        let black = luma(
            scanned.get_pixel(40, 40).0[0],
            scanned.get_pixel(40, 40).0[1],
            scanned.get_pixel(40, 40).0[2],
        );
        assert!(black <= 60, "black ink lifted to {black}");
    }

    #[test]
    fn crisp_bw_is_near_binary_grayscale() {
        let mut src = RgbImage::from_pixel(80, 80, Rgb([248, 248, 248]));
        for py in 20..28 {
            for px in 20..28 {
                src.put_pixel(px, py, Rgb([12, 12, 12]));
            }
        }
        let scanned = scan_document_image(&src, ScanMode::BlackAndWhite);
        let paper = scanned.get_pixel(4, 4).0;
        assert_eq!(paper, [255, 255, 255]);
        for py in 20..28 {
            for px in 20..28 {
                let pixel = scanned.get_pixel(px, py).0;
                assert_eq!(pixel[0], pixel[1]);
                assert_eq!(pixel[1], pixel[2]);
                assert!(pixel[0] < 40, "ink stayed gray: {pixel:?}");
            }
        }
    }

    #[test]
    fn png_to_jpeg_decodes_and_does_not_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let src_path = dir.path().join("page.png");
        save_png(&src_path, &RgbImage::from_pixel(8, 8, Rgb([20, 40, 60])));
        std::fs::write(dir.path().join("page.jpg"), b"keep").unwrap();
        let cancel = CancellationToken::new();
        let outputs =
            process_images(ImageOperation::ToJpeg, &[src_path], dir.path(), &cancel).unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(file_name(&outputs[0]), "page (2).jpg");
        assert_eq!(std::fs::read(dir.path().join("page.jpg")).unwrap(), b"keep");
        let decoded = image::open(&outputs[0]).unwrap().to_rgb8();
        assert_eq!(decoded.dimensions(), (8, 8));
    }

    #[test]
    fn png_to_webp_decodes() {
        let dir = tempfile::tempdir().unwrap();
        let src_path = dir.path().join("mark.png");
        save_png(&src_path, &RgbImage::from_pixel(6, 10, Rgb([200, 10, 10])));
        let outputs = process_images(
            ImageOperation::ToWebp,
            &[src_path],
            dir.path(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(file_name(&outputs[0]), "mark.webp");
        let decoded = image::open(&outputs[0]).unwrap().to_rgb8();
        assert_eq!(decoded.dimensions(), (6, 10));
    }

    #[test]
    fn resize_1920_caps_long_edge_without_clobber() {
        let dir = tempfile::tempdir().unwrap();
        let src_path = dir.path().join("wide.png");
        save_png(
            &src_path,
            &RgbImage::from_pixel(1930, 30, Rgb([180, 180, 190])),
        );
        let outputs = process_images(
            ImageOperation::Resize1920,
            std::slice::from_ref(&src_path),
            dir.path(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_ne!(outputs[0], src_path);
        assert_eq!(file_name(&outputs[0]), "wide (2).png");
        let decoded = image::open(&outputs[0]).unwrap().to_rgb8();
        assert_eq!(decoded.width(), 1920);
        assert!(decoded.height() <= 30);
        assert!(decoded.height() >= 28);
    }

    #[test]
    fn scan_outputs_use_non_clobber_doc_scan_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("doc_scan.jpg"), b"keep").unwrap();
        let mut paths = Vec::new();
        for name in ["a.png", "b.png"] {
            let path = dir.path().join(name);
            save_png(&path, &RgbImage::from_pixel(12, 12, Rgb([230, 230, 230])));
            paths.push(path);
        }
        let outputs = process_images(
            ImageOperation::ScanColor,
            &paths,
            dir.path(),
            &CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(file_name(&outputs[0]), "doc_scan (2).jpg");
        assert_eq!(file_name(&outputs[1]), "doc_scan (3).jpg");
        assert_eq!(
            std::fs::read(dir.path().join("doc_scan.jpg")).unwrap(),
            b"keep"
        );
        assert!(image::open(&outputs[0]).is_ok());
    }

    #[test]
    fn images_to_pdf_builds_valid_multipage_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Images.pdf"), b"keep").unwrap();
        let first = dir.path().join("one.png");
        let second = dir.path().join("two.png");
        save_png(&first, &RgbImage::from_pixel(16, 16, Rgb([220, 20, 20])));
        save_png(&second, &RgbImage::from_pixel(20, 10, Rgb([20, 40, 200])));
        let output = non_clobber_path(dir.path(), "Images", "pdf");
        assert_eq!(file_name(&output), "Images (2).pdf");
        let pages = images_to_pdf(&[first, second], &output, &CancellationToken::new()).unwrap();
        assert_eq!(pages, 2);
        assert_eq!(
            std::fs::read(dir.path().join("Images.pdf")).unwrap(),
            b"keep"
        );
        let bytes = std::fs::read(&output).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(
            bytes
                .windows(6)
                .any(|window| window == b"%\xE2\xE3\xCF\xD3\n")
        );
        let text_markers: &[&[u8]] = &[
            b"/Type /Catalog",
            b"/Type /Pages",
            b"/Count 2",
            b"/Type /XObject",
            b"/Subtype /Image",
            b"/ColorSpace /DeviceRGB",
            b"/BitsPerComponent 8",
            b"/Filter /DCTDecode",
            b"/Width 16 ",
            b"/Width 20 ",
            b"/MediaBox [0 0 595 842]",
            b"/MediaBox [0 0 842 595]",
            b"xref",
            b"trailer",
            b"startxref",
            b"%%EOF",
        ];
        for marker in text_markers {
            assert!(
                bytes.windows(marker.len()).any(|window| window == *marker),
                "missing {}",
                String::from_utf8_lossy(marker)
            );
        }
        assert!(bytes.ends_with(b"%%EOF\n"));
        let start = bytes
            .windows(10)
            .rposition(|window| window == b"startxref\n")
            .unwrap();
        let line = &bytes[start + 10..];
        let digits = line
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .copied()
            .collect::<Vec<_>>();
        let xref_at: usize = std::str::from_utf8(&digits).unwrap().parse().unwrap();
        assert_eq!(&bytes[xref_at..xref_at + 4], b"xref");
        let mut search_from = 0usize;
        let mut jpegs = 0usize;
        while let Some(relative) = bytes[search_from..]
            .windows(10)
            .position(|window| window == b"/DCTDecode")
        {
            let at = search_from + relative;
            let stream_rel = bytes[at..]
                .windows(7)
                .position(|window| window == b"stream\n")
                .unwrap();
            let jpeg_at = at + stream_rel + 7;
            assert_eq!(&bytes[jpeg_at..jpeg_at + 2], &[0xFF, 0xD8]);
            jpegs += 1;
            search_from = jpeg_at + 2;
        }
        assert_eq!(jpegs, 2);
    }

    #[test]
    fn pixel_bomb_rejected_without_decoding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bomb.bmp");
        std::fs::write(&path, craft_bmp(8001, 8001)).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() < 1024);
        let error = validate_image_input(&path).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("64 megapixel"),
            "expected a pixel-limit rejection, got {message}"
        );
        assert!(!message.to_ascii_lowercase().contains("decode"));
    }

    #[test]
    fn byte_bomb_rejected_before_decode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("huge.png");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_INPUT_IMAGE_BYTES + 1).unwrap();
        drop(file);
        let error = validate_image_input(&path).unwrap_err();
        let message = format!("{error:#}");
        assert!(
            message.contains("64 MiB"),
            "expected a byte-limit rejection, got {message}"
        );
        assert!(!message.to_ascii_lowercase().contains("decode"));
    }

    #[test]
    fn global_query_requires_image_and_keyword() {
        let plugin = ImageToolsPlugin::new();
        let cloned = plugin.clone();
        assert!(!plugin.matches_global_query("scan"));
        assert!(!plugin.matches_global_query("png"));
        assert!(!plugin.matches_global_query("picture.bmp"));
        assert!(plugin.matches_global_query("photo.png"));
        assert!(plugin.matches_global_query("scan ~/Desk/photo.png"));
        assert!(plugin.matches_global_query("图片转pdf a.webp"));
        assert!(cloned.matches_global_query("去exif \"shot.JPEG\""));
        plugin.set_active_context(None, vec![PathBuf::from("/tmp/a.jpg")]);
        assert!(plugin.matches_global_query("去exif"));
        assert!(plugin.matches_global_query("缩放"));
        assert!(!plugin.matches_global_query("hello"));
        plugin.set_active_context(None, vec![PathBuf::from("/tmp/notes.txt")]);
        assert!(!plugin.matches_global_query("scan notes.txt"));
    }

    #[test]
    fn pdf_action_titles_follow_image_count() {
        let dir = PathBuf::from("/tmp/spark-image-tools");
        let one = items_for_query("pdf", &[PathBuf::from("/tmp/a.png")], Some(&dir), 20);
        let two = items_for_query(
            "pdf",
            &[PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.jpg")],
            Some(&dir),
            20,
        );
        let one_pdf = one.iter().find(|item| item.title.contains("PDF")).unwrap();
        let two_pdf = two.iter().find(|item| item.title.contains("PDF")).unwrap();
        assert_eq!(one_pdf.title, "Convert Image to PDF");
        assert_eq!(two_pdf.title, "Merge 2 Images to PDF");
        assert!(matches!(
            &one_pdf.primary_action,
            ItemAction::ExecutePlugin { action_id, .. } if action_id == "to_pdf"
        ));
    }

    #[test]
    fn cancelled_pdf_does_not_write() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        save_png(&src, &RgbImage::from_pixel(4, 4, Rgb([1, 2, 3])));
        let output = dir.path().join("Images.pdf");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let error = images_to_pdf(&[src], &output, &cancel).unwrap_err();
        assert!(error.to_string().contains("cancelled"));
        assert!(!output.exists());
    }

    #[test]
    fn strip_exif_removes_app1_gps_and_keeps_a_decodable_image() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("photo.jpeg");
        let image = RgbImage::from_fn(8, 6, |x, y| Rgb([20 + x as u8, 40, 180 + y as u8]));
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&image)
            .unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]));
        let payload = b"Exif\0\0GPSLatitude\0GPSLongitude\0";
        let segment_len = u16::try_from(payload.len() + 2).unwrap();
        let mut tagged = Vec::with_capacity(jpeg.len() + payload.len() + 4);
        tagged.extend_from_slice(&jpeg[..2]);
        tagged.extend_from_slice(&[0xff, 0xe1]);
        tagged.extend_from_slice(&segment_len.to_be_bytes());
        tagged.extend_from_slice(payload);
        tagged.extend_from_slice(&jpeg[2..]);
        std::fs::write(&source, &tagged).unwrap();
        assert!(tagged.windows(6).any(|window| window == b"Exif\0\0"));
        assert!(tagged.windows(11).any(|window| window == b"GPSLatitude"));

        let outputs = process_images(
            ImageOperation::StripExif,
            std::slice::from_ref(&source),
            dir.path(),
            &tokio_util::sync::CancellationToken::new(),
        )
        .unwrap();
        assert_eq!(outputs.len(), 1);
        let stripped = std::fs::read(&outputs[0]).unwrap();
        assert!(
            !stripped.windows(6).any(|window| window == b"Exif\0\0"),
            "EXIF APP1 marker survived"
        );
        assert!(
            !stripped.windows(11).any(|window| window == b"GPSLatitude"),
            "GPSLatitude survived"
        );
        let decoded = image::ImageReader::open(&outputs[0])
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8();
        assert_eq!(decoded.dimensions(), (8, 6));
        let pixel = decoded.get_pixel(1, 1).0;
        assert!(
            pixel[2] > pixel[0],
            "decoded pixel lost its color: {pixel:?}"
        );
    }
}
