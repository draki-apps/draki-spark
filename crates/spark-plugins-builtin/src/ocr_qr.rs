//! Offline screen-region OCR and pure-Rust QR scanning.
//!
//! Registry wiring lives outside this file:
//! - `OcrQrPlugin::new()` goes in `installed_plugins`
//! - untriggered id `"ocr-qr"` calls [`OcrQrPlugin::matches_global_query`]
//! - on summon, [`OcrQrPlugin::set_active_context`] receives the active directory
//!   and the current file selection

#![cfg_attr(not(test), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GrayImage, Luma};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

/// Refuse images larger than 32 MiB before decoding.
pub const MAX_QR_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// Refuse images larger than 64 megapixels before decoding.
pub const MAX_QR_PIXELS: u64 = 64_000_000;

const MAX_ORIGINAL_EDGE: u32 = 1_800;
const MAX_HALF_EDGE: u32 = 900;
const MIN_QR_EDGE: u32 = 29;
const MAX_SELECTED_IMAGES: usize = 8;

const GLOBAL_QUERIES: &[&str] = &[
    "ocr",
    "识字",
    "文字识别",
    "截屏识字",
    "截图识字",
    "scan qr",
    "scanqr",
    "扫二维码",
    "识别二维码",
    "扫描二维码",
    "扫码",
    "解码二维码",
    "qr scan",
];

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "tiff", "gif"];

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "ocr-qr",
    name: "Screen OCR & QR Scanner",
    description: "Offline screen OCR and pure-Rust QR scanning from screenshot, clipboard, or image files",
    trigger: "ocr",
    icon_key: "qrcode",
    accent_hex: "#06B6D4",
    category: "Utilities",
    placeholder: "Capture screen OCR, scan QR code from screen/clipboard/image",
    debounce_ms: 20,
};

#[derive(Clone, Default)]
struct ActiveContext {
    active_dir: Option<PathBuf>,
    selected_files: Vec<PathBuf>,
}

/// Screen OCR and pure-Rust QR actions. Cloning shares the active selection.
#[derive(Clone)]
pub struct OcrQrPlugin {
    context: Arc<Mutex<ActiveContext>>,
}

impl OcrQrPlugin {
    pub fn new() -> Self {
        Self {
            context: Arc::new(Mutex::new(ActiveContext::default())),
        }
    }

    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        *util::lock(&self.context) = ActiveContext {
            active_dir,
            selected_files,
        };
    }

    /// Exact launcher summons such as `ocr`, `识字`, `扫码`, and `scan qr`.
    pub fn matches_global_query(&self, query: &str) -> bool {
        matches_phrase(query)
    }

    async fn run_query(&self, ctx: &QueryContext, cancel: &CancellationToken) -> Vec<SearchItem> {
        if cancel.is_cancelled() || !query_is_active(ctx) {
            return Vec::new();
        }
        let (active_dir, selected_files) = {
            let guard = util::lock(&self.context);
            (guard.active_dir.clone(), guard.selected_files.clone())
        };
        let mut items = file_items(&resolve_selected(&active_dir, &selected_files));
        items.extend(standard_items());
        util::finalize(items, ctx.limit)
    }

    async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match action_id {
            "screen_ocr" => screen_ocr(cancel).await,
            "scan_screen_qr" => scan_screen_qr(cancel).await,
            "scan_clipboard_qr" => scan_clipboard_qr(cancel).await,
            "ocr_clipboard" => ocr_clipboard(cancel).await,
            "scan_file_qr" => scan_file_qr(payload, cancel).await,
            "ocr_file" => ocr_file(payload, cancel).await,
            other => anyhow::bail!("unsupported ocr-qr action `{other}`"),
        }
    }
}

impl BuiltinPlugin for OcrQrPlugin {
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

/// Decode every UTF-8 QR payload in an encoded image.
///
/// Byte size and pixel count are rejected before the full pixel decode.
pub fn decode_qr_from_image_bytes(bytes: &[u8]) -> anyhow::Result<Vec<String>> {
    ensure_byte_limit(u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .context("guess image format")?
        .into_dimensions()
        .context("read image dimensions")?;
    ensure_pixel_limit(width, height)?;
    let image = image::load_from_memory(bytes).context("decode image")?;
    Ok(decode_dynamic(image))
}

/// Decode every UTF-8 QR payload in an image file.
///
/// File size is checked first. Pixel count uses [`image::image_dimensions`] before the full decode.
pub fn decode_qr_from_file(path: &Path) -> anyhow::Result<Vec<String>> {
    let len = std::fs::metadata(path)
        .with_context(|| format!("stat {}", path.display()))?
        .len();
    ensure_byte_limit(len)?;
    let (width, height) = image::image_dimensions(path)
        .with_context(|| format!("read image dimensions for {}", path.display()))?;
    ensure_pixel_limit(width, height)?;
    let image = image::open(path).with_context(|| format!("decode {}", path.display()))?;
    Ok(decode_dynamic(image))
}

fn ensure_byte_limit(len: u64) -> anyhow::Result<()> {
    let max = MAX_QR_IMAGE_BYTES as u64;
    if len > max {
        anyhow::bail!("image is {len} bytes which exceeds the {max} byte safety limit");
    }
    Ok(())
}

fn ensure_pixel_limit(width: u32, height: u32) -> anyhow::Result<()> {
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_QR_PIXELS {
        anyhow::bail!(
            "image is {width}x{height} ({pixels} pixels) which exceeds the {MAX_QR_PIXELS} pixel safety limit"
        );
    }
    Ok(())
}

fn decode_dynamic(image: DynamicImage) -> Vec<String> {
    decode_luma(image.to_luma8())
}

fn decode_luma(gray: GrayImage) -> Vec<String> {
    let prepared = cap_long_edge(gray, MAX_ORIGINAL_EDGE);
    let mut found = Vec::new();
    scan_prepared(&prepared, &mut found);
    if !found.is_empty() {
        return found;
    }

    let half = downscale_half(&prepared);
    if half.dimensions() != prepared.dimensions() {
        scan_prepared(&half, &mut found);
        if !found.is_empty() {
            return found;
        }
    }

    scan_high_contrast(&prepared, &mut found);
    found
}

fn cap_long_edge(image: GrayImage, max_edge: u32) -> GrayImage {
    let (width, height) = image.dimensions();
    let long_edge = width.max(height);
    if long_edge <= max_edge || long_edge == 0 {
        return image;
    }
    let scale = f64::from(max_edge) / f64::from(long_edge);
    resize_triangle(&image, scaled_dim(width, scale), scaled_dim(height, scale))
}

fn downscale_half(image: &GrayImage) -> GrayImage {
    let (width, height) = image.dimensions();
    let mut next_width = (width / 2).max(1);
    let mut next_height = (height / 2).max(1);
    let long_edge = next_width.max(next_height);
    if long_edge > MAX_HALF_EDGE {
        let scale = f64::from(MAX_HALF_EDGE) / f64::from(long_edge);
        next_width = scaled_dim(next_width, scale);
        next_height = scaled_dim(next_height, scale);
    }
    resize_triangle(image, next_width, next_height)
}

fn scaled_dim(value: u32, scale: f64) -> u32 {
    let scaled = (f64::from(value) * scale).round().max(1.0);
    let truncated = scaled.min(f64::from(u32::MAX)) as u32;
    truncated.max(1)
}

fn resize_triangle(image: &GrayImage, width: u32, height: u32) -> GrayImage {
    imageops::resize(image, width.max(1), height.max(1), FilterType::Triangle)
}

fn scan_high_contrast(gray: &GrayImage, found: &mut Vec<String>) {
    let stretched = contrast_stretch(gray);
    scan_prepared(&otsu_binarize(&stretched), found);
    if !found.is_empty() {
        return;
    }
    let inverted = invert_luma(&stretched);
    scan_prepared(&inverted, found);
    if !found.is_empty() {
        return;
    }
    scan_prepared(&otsu_binarize(&inverted), found);
    if !found.is_empty() {
        return;
    }
    scan_prepared(&adaptive_binarize(&stretched), found);
    if !found.is_empty() {
        return;
    }
    scan_prepared(&adaptive_binarize(&inverted), found);
}

fn scan_prepared(gray: &GrayImage, found: &mut Vec<String>) {
    let (width, height) = gray.dimensions();
    if width < MIN_QR_EDGE || height < MIN_QR_EDGE {
        return;
    }
    let mut prepared = rqrr::PreparedImage::prepare(gray.clone());
    for grid in prepared.detect_grids() {
        let Ok((_meta, content)) = grid.decode() else {
            continue;
        };
        push_payload(found, &content);
    }
}

fn push_payload(found: &mut Vec<String>, payload: &str) {
    let payload = payload.trim();
    if payload.is_empty() || found.iter().any(|existing| existing == payload) {
        return;
    }
    found.push(payload.to_owned());
}

fn contrast_stretch(src: &GrayImage) -> GrayImage {
    let mut min_value = 255u8;
    let mut max_value = 0u8;
    for pixel in src.pixels() {
        let value = pixel.0[0];
        min_value = min_value.min(value);
        max_value = max_value.max(value);
    }
    if max_value <= min_value {
        return src.clone();
    }
    let span = u32::from(max_value - min_value);
    let mut out = GrayImage::new(src.width(), src.height());
    for (src_pixel, dst_pixel) in src.pixels().zip(out.pixels_mut()) {
        let stretched = u32::from(src_pixel.0[0].saturating_sub(min_value)) * 255 / span;
        dst_pixel.0[0] = u8::try_from(stretched).unwrap_or(255);
    }
    out
}

fn otsu_threshold(src: &GrayImage) -> u8 {
    let mut histogram = [0u32; 256];
    for pixel in src.pixels() {
        histogram[usize::from(pixel.0[0])] += 1;
    }
    let total = u64::from(src.width()) * u64::from(src.height());
    if total == 0 {
        return 128;
    }
    let mut sum_all = 0u64;
    for (value, count) in histogram.iter().enumerate() {
        sum_all += value as u64 * u64::from(*count);
    }
    let mut sum_background = 0u64;
    let mut weight_background = 0u64;
    let mut best = 0f64;
    let mut threshold = 128u8;
    for (value, count) in histogram.iter().enumerate() {
        weight_background += u64::from(*count);
        if weight_background == 0 {
            continue;
        }
        let weight_foreground = total - weight_background;
        if weight_foreground == 0 {
            break;
        }
        sum_background += value as u64 * u64::from(*count);
        let mean_background = sum_background as f64 / weight_background as f64;
        let mean_foreground = (sum_all - sum_background) as f64 / weight_foreground as f64;
        let difference = mean_background - mean_foreground;
        let between = weight_background as f64 * weight_foreground as f64 * difference * difference;
        if between > best {
            best = between;
            threshold = u8::try_from(value).unwrap_or(255);
        }
    }
    threshold
}

fn otsu_binarize(src: &GrayImage) -> GrayImage {
    binarize(src, otsu_threshold(src))
}

fn binarize(src: &GrayImage, threshold: u8) -> GrayImage {
    let mut out = GrayImage::new(src.width(), src.height());
    for (src_pixel, dst_pixel) in src.pixels().zip(out.pixels_mut()) {
        dst_pixel.0[0] = if src_pixel.0[0] > threshold { 255 } else { 0 };
    }
    out
}

fn invert_luma(src: &GrayImage) -> GrayImage {
    let mut image = src.clone();
    imageops::invert(&mut image);
    image
}

fn adaptive_binarize(src: &GrayImage) -> GrayImage {
    let width = src.width() as usize;
    let height = src.height() as usize;
    if width == 0 || height == 0 {
        return src.clone();
    }
    let stride = width + 1;
    let mut integral = vec![0u64; stride * (height + 1)];
    for y in 0..height {
        let mut row_sum = 0u64;
        for x in 0..width {
            row_sum += u64::from(src.get_pixel(x as u32, y as u32).0[0]);
            let index = (y + 1) * stride + (x + 1);
            integral[index] = integral[index - stride] + row_sum;
        }
    }
    let radius = (width.min(height) / 16).clamp(8, 31);
    let mut out = GrayImage::new(src.width(), src.height());
    for y in 0..height {
        let y0 = y.saturating_sub(radius);
        let y1 = (y + radius).min(height - 1);
        for x in 0..width {
            let x0 = x.saturating_sub(radius);
            let x1 = (x + radius).min(width - 1);
            let area = ((x1 - x0 + 1) * (y1 - y0 + 1)) as u64;
            let sum = rect_sum(&integral, stride, x0, y0, x1, y1);
            let mean = sum / area.max(1);
            let pixel = u64::from(src.get_pixel(x as u32, y as u32).0[0]);
            out.put_pixel(
                x as u32,
                y as u32,
                Luma([if pixel < mean { 0 } else { 255 }]),
            );
        }
    }
    out
}

fn rect_sum(integral: &[u64], stride: usize, x0: usize, y0: usize, x1: usize, y1: usize) -> u64 {
    let top_left = integral[y0 * stride + x0];
    let top_right = integral[y0 * stride + (x1 + 1)];
    let bottom_left = integral[(y1 + 1) * stride + x0];
    let bottom_right = integral[(y1 + 1) * stride + (x1 + 1)];
    bottom_right + top_left - top_right - bottom_left
}

fn matches_phrase(query: &str) -> bool {
    let query = query.trim();
    !query.is_empty()
        && GLOBAL_QUERIES
            .iter()
            .any(|candidate| query.eq_ignore_ascii_case(candidate))
}

fn query_is_active(ctx: &QueryContext) -> bool {
    match util::normalized_trigger(ctx) {
        Some(trigger) => trigger.eq_ignore_ascii_case(META.trigger),
        None => matches_phrase(util::search_text(ctx)),
    }
}

fn resolve_selected(active_dir: &Option<PathBuf>, files: &[PathBuf]) -> Vec<PathBuf> {
    files
        .iter()
        .map(|path| resolve_path(active_dir, path))
        .collect()
}

fn resolve_path(active_dir: &Option<PathBuf>, path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    match active_dir {
        Some(dir) => dir.join(path),
        None => path.to_path_buf(),
    }
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|candidate| extension.eq_ignore_ascii_case(candidate))
        })
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn file_items(paths: &[PathBuf]) -> Vec<SearchItem> {
    let mut items = Vec::new();
    let mut score = 2_400_i64;
    for path in paths
        .iter()
        .filter(|path| is_image_path(path))
        .take(MAX_SELECTED_IMAGES)
    {
        let label = file_label(path);
        let payload = path.to_string_lossy().into_owned();
        let subtitle = util::shorten_path(path);
        items.push(action_item(
            &format!("ocr-qr:scan-file:{payload}"),
            &format!("Scan QR Code in {label}"),
            &subtitle,
            "QR",
            score,
            "scan_file_qr",
            &payload,
            Some(payload.clone()),
            ItemKind::File,
        ));
        score -= 5;
        items.push(action_item(
            &format!("ocr-qr:ocr-file:{payload}"),
            &format!("OCR Text from {label}"),
            &subtitle,
            "OCR",
            score,
            "ocr_file",
            &payload,
            Some(payload.clone()),
            ItemKind::File,
        ));
        score -= 5;
    }
    items
}

fn standard_items() -> Vec<SearchItem> {
    vec![
        action_item(
            "ocr-qr:screen-ocr",
            "Screen OCR (Capture Region & Copy Text)",
            "Capture a region, copy recognized text, and hand off 2FA QR codes",
            "OCR",
            1_600,
            "screen_ocr",
            "",
            None,
            ItemKind::Plugin,
        ),
        action_item(
            "ocr-qr:scan-screen",
            "Scan QR Code from Screen",
            "Capture a region and decode a QR code on device",
            "QR",
            1_500,
            "scan_screen_qr",
            "",
            None,
            ItemKind::Plugin,
        ),
        action_item(
            "ocr-qr:scan-clipboard",
            "Scan QR Code from Clipboard Image",
            "Decode a QR code from the image on the clipboard",
            "Clipboard",
            1_400,
            "scan_clipboard_qr",
            "",
            None,
            ItemKind::Plugin,
        ),
        action_item(
            "ocr-qr:ocr-clipboard",
            "OCR Clipboard Image",
            "Recognize text in the clipboard image and copy it",
            "OCR",
            1_300,
            "ocr_clipboard",
            "",
            None,
            ItemKind::Plugin,
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn action_item(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    score: i64,
    action_id: &str,
    payload: &str,
    path: Option<String>,
    kind: ItemKind,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind,
        icon_key: META.icon_key.to_owned(),
        path,
        preview_text: None,
        badge: Some(badge.to_owned()),
        score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: action_id.to_owned(),
            payload: payload.to_owned(),
        },
        secondary: Vec::new(),
    })
}

fn outcome_for_payloads(payloads: &[String]) -> PluginActionOutcome {
    match preferred_payload(payloads) {
        Some(payload) => qr_payload_outcome(payload),
        None => PluginActionOutcome {
            close_launcher: false,
            toast: Some("No QR code found".to_owned()),
            ..PluginActionOutcome::default()
        },
    }
}

fn preferred_payload(payloads: &[String]) -> Option<&str> {
    payloads
        .iter()
        .find(|payload| is_otpauth(payload))
        .or_else(|| payloads.first())
        .map(String::as_str)
}

fn qr_payload_outcome(payload: &str) -> PluginActionOutcome {
    let payload = payload.trim();
    if is_otpauth(payload) {
        return otpauth_outcome(payload, OtpHandoff::AddToVault);
    }
    if is_safe_web_url(payload) {
        return PluginActionOutcome {
            close_launcher: true,
            copy_text: Some(payload.to_owned()),
            open_url: Some(payload.to_owned()),
            toast: Some("Scanned & opened QR URL".to_owned()),
            ..PluginActionOutcome::default()
        };
    }
    PluginActionOutcome {
        close_launcher: true,
        copy_text: Some(payload.to_owned()),
        toast: Some("Scanned QR code copied".to_owned()),
        ..PluginActionOutcome::default()
    }
}

fn screen_ocr_outcome(text: &str, payloads: &[String]) -> PluginActionOutcome {
    if let Some(payload) = payloads.iter().find(|payload| is_otpauth(payload)) {
        return otpauth_outcome(payload, OtpHandoff::SaveToVault);
    }
    if ocr_text_is_minimal(text)
        && let Some(payload) = payloads.first()
    {
        return qr_payload_outcome(payload);
    }
    ocr_text_outcome(text)
}

fn ocr_text_outcome(text: &str) -> PluginActionOutcome {
    let text = text.trim();
    if text.is_empty() {
        return PluginActionOutcome {
            close_launcher: false,
            toast: Some("No text recognized".to_owned()),
            ..PluginActionOutcome::default()
        };
    }
    let chars = text.chars().count();
    PluginActionOutcome {
        close_launcher: true,
        copy_text: Some(text.to_owned()),
        toast: Some(format!("OCR copied {chars} chars")),
        ..PluginActionOutcome::default()
    }
}

#[derive(Clone, Copy)]
enum OtpHandoff {
    AddToVault,
    SaveToVault,
}

fn otpauth_outcome(payload: &str, handoff: OtpHandoff) -> PluginActionOutcome {
    let payload = payload.trim();
    let toast = match handoff {
        OtpHandoff::AddToVault => "Detected 2FA QR — press Enter to add to TOTP Vault",
        OtpHandoff::SaveToVault => "Detected 2FA QR code — press Enter to save to TOTP Vault",
    };
    PluginActionOutcome {
        close_launcher: false,
        replace_query: Some(format!("otp add {payload}")),
        toast: Some(toast.to_owned()),
        ..PluginActionOutcome::default()
    }
}

fn is_otpauth(payload: &str) -> bool {
    payload
        .trim()
        .to_ascii_lowercase()
        .starts_with("otpauth://")
}

fn is_safe_web_url(payload: &str) -> bool {
    let lowered = payload.to_ascii_lowercase();
    if !(lowered.starts_with("https://") || lowered.starts_with("http://")) {
        return false;
    }
    if payload
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    url::Url::parse(payload)
        .ok()
        .is_some_and(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
}

fn ocr_text_is_minimal(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.chars().count() <= 12 {
        return true;
    }
    trimmed.chars().filter(|ch| ch.is_alphanumeric()).count() < 8
}

async fn screen_ocr(cancel: &CancellationToken) -> anyhow::Result<PluginActionOutcome> {
    let Some(path) = spark_core::ocr::capture_screen_region_png(cancel.clone()).await? else {
        return Ok(capture_cancelled());
    };
    let _cleanup = TempCleanup(path.clone());
    let text_result = spark_core::ocr::recognize_text_async(path.clone(), cancel.clone()).await;
    let payloads = qr_payloads_from_path(&path, cancel).await;
    if payloads.iter().any(|payload| is_otpauth(payload)) {
        let text = text_result.as_ref().map(String::as_str).unwrap_or("");
        return Ok(screen_ocr_outcome(text, &payloads));
    }
    match text_result {
        Ok(text) => Ok(screen_ocr_outcome(&text, &payloads)),
        Err(_) if !payloads.is_empty() => Ok(screen_ocr_outcome("", &payloads)),
        Err(err) => Err(err),
    }
}

async fn scan_screen_qr(cancel: &CancellationToken) -> anyhow::Result<PluginActionOutcome> {
    let Some(path) = spark_core::ocr::capture_screen_region_png(cancel.clone()).await? else {
        return Ok(capture_cancelled());
    };
    let _cleanup = TempCleanup(path.clone());
    let path_for_decode = path.clone();
    match util::blocking(cancel, move || decode_qr_from_file(&path_for_decode)).await {
        None => anyhow::bail!("cancelled"),
        Some(result) => result.map(|payloads| outcome_for_payloads(&payloads)),
    }
}

async fn scan_clipboard_qr(cancel: &CancellationToken) -> anyhow::Result<PluginActionOutcome> {
    let Some((bytes, _, _)) = spark_core::ocr::read_clipboard_png() else {
        return Ok(missing_clipboard_image());
    };
    match util::blocking(cancel, move || decode_qr_from_image_bytes(&bytes)).await {
        None => anyhow::bail!("cancelled"),
        Some(result) => result.map(|payloads| outcome_for_payloads(&payloads)),
    }
}

async fn ocr_clipboard(cancel: &CancellationToken) -> anyhow::Result<PluginActionOutcome> {
    let Some((bytes, _, _)) = spark_core::ocr::read_clipboard_png() else {
        return Ok(missing_clipboard_image());
    };
    let path = write_temp_png(&bytes)?;
    let _cleanup = TempCleanup(path.clone());
    let text = spark_core::ocr::recognize_text_async(path, cancel.clone()).await?;
    Ok(ocr_text_outcome(&text))
}

async fn scan_file_qr(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let path = image_payload_path(payload)?;
    match util::blocking(cancel, move || decode_qr_from_file(&path)).await {
        None => anyhow::bail!("cancelled"),
        Some(result) => result.map(|payloads| outcome_for_payloads(&payloads)),
    }
}

async fn ocr_file(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let path = image_payload_path(payload)?;
    let text = spark_core::ocr::recognize_text_async(path, cancel.clone()).await?;
    Ok(ocr_text_outcome(&text))
}

fn image_payload_path(payload: &str) -> anyhow::Result<PathBuf> {
    let payload = payload.trim();
    if payload.is_empty() {
        anyhow::bail!("missing image path");
    }
    let path = PathBuf::from(payload);
    if !is_image_path(&path) {
        anyhow::bail!("not a supported image file");
    }
    Ok(path)
}

async fn qr_payloads_from_path(path: &Path, cancel: &CancellationToken) -> Vec<String> {
    let path = path.to_path_buf();
    match util::blocking(cancel, move || decode_qr_from_file(&path)).await {
        Some(Ok(payloads)) => payloads,
        _ => Vec::new(),
    }
}

fn capture_cancelled() -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: false,
        toast: Some("Screen capture cancelled".to_owned()),
        ..PluginActionOutcome::default()
    }
}

fn missing_clipboard_image() -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: false,
        toast: Some("Clipboard has no image".to_owned()),
        ..PluginActionOutcome::default()
    }
}

fn write_temp_png(bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let path = temp_png_path();
    std::fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))?;
    Ok(path)
}

fn temp_png_path() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("spark-ocr-{sequence}-{nanos}.png"))
}

struct TempCleanup(PathBuf);

impl Drop for TempCleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use spark_core::{ItemAction, QueryContext};
    use tokio_util::sync::CancellationToken;

    use super::*;

    const GITHUB: &str = "https://github.com/draki-apps/spark";
    const OTPAUTH: &str =
        "otpauth://totp/GitHub:alice@example.com?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
    const CHINESE: &str = "你好 Spark 二维码";

    fn cancel() -> CancellationToken {
        CancellationToken::new()
    }

    fn query(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn render_qr(payload: &str, inverted: bool) -> GrayImage {
        let code = qrcode::QrCode::new(payload.as_bytes()).expect("encode qr");
        let quiet = 4u32;
        let scale = 8u32;
        let modules = u32::try_from(code.width()).expect("qr width");
        let size = (modules + quiet * 2) * scale;
        let dark = if inverted { 255 } else { 0 };
        let light = if inverted { 0 } else { 255 };
        GrayImage::from_fn(size, size, |x, y| {
            let module_x = x / scale;
            let module_y = y / scale;
            let inside = module_x >= quiet
                && module_y >= quiet
                && module_x < modules + quiet
                && module_y < modules + quiet;
            let value = if !inside {
                light
            } else {
                let color = code[((module_x - quiet) as usize, (module_y - quiet) as usize)];
                if color == qrcode::Color::Dark {
                    dark
                } else {
                    light
                }
            };
            Luma([value])
        })
    }

    fn encode_png(image: GrayImage) -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageLuma8(image)
            .write_to(&mut cursor, image::ImageFormat::Png)
            .expect("encode png");
        cursor.into_inner()
    }

    fn assert_decodes(payload: &str, inverted: bool) {
        let bytes = encode_png(render_qr(payload, inverted));
        let decoded = decode_qr_from_image_bytes(&bytes).expect("decode bytes");
        assert_eq!(decoded, vec![payload.to_owned()]);
    }

    fn plugin_action(item: &SearchItem) -> (&str, &str) {
        match &item.primary_action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => (action_id.as_str(), payload.as_str()),
            other => panic!("expected plugin action, got {other:?}"),
        }
    }

    #[test]
    fn decodes_github_url_qr() {
        assert_decodes(GITHUB, false);
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("github.png");
        std::fs::write(&path, encode_png(render_qr(GITHUB, false))).expect("write png");
        let decoded = decode_qr_from_file(&path).expect("decode file");
        assert_eq!(decoded, vec![GITHUB.to_owned()]);
    }

    #[test]
    fn decodes_otpauth_qr() {
        assert_decodes(OTPAUTH, false);
    }

    #[test]
    fn decodes_chinese_utf8_qr() {
        assert_decodes(CHINESE, false);
    }

    #[test]
    fn decodes_inverted_dark_mode_qr() {
        assert_decodes(GITHUB, true);
        assert_decodes(OTPAUTH, true);
    }

    #[test]
    fn dedup_preserves_first_seen_order() {
        let mut found = Vec::new();
        push_payload(&mut found, " https://example.com ");
        push_payload(&mut found, "https://example.com");
        push_payload(&mut found, "");
        push_payload(&mut found, OTPAUTH);
        push_payload(&mut found, OTPAUTH);
        push_payload(&mut found, CHINESE);
        assert_eq!(
            found,
            vec![
                "https://example.com".to_owned(),
                OTPAUTH.to_owned(),
                CHINESE.to_owned(),
            ]
        );
    }

    #[test]
    fn duplicate_qrs_in_one_image_decode_once_and_distinct_payloads_both_survive() {
        let same = render_qr(GITHUB, false);
        let stacked = stack_horizontal(&[same.clone(), same]);
        let decoded = decode_qr_from_image_bytes(&encode_png(stacked)).expect("decode duplicates");
        assert_eq!(decoded, vec![GITHUB.to_owned()]);

        let distinct = stack_horizontal(&[render_qr(GITHUB, false), render_qr(CHINESE, false)]);
        let decoded = decode_qr_from_image_bytes(&encode_png(distinct)).expect("decode distinct");
        assert!(decoded.contains(&GITHUB.to_owned()), "{decoded:?}");
        assert!(decoded.contains(&CHINESE.to_owned()), "{decoded:?}");
        assert_eq!(decoded.len(), 2, "{decoded:?}");
    }

    fn stack_horizontal(images: &[GrayImage]) -> GrayImage {
        let gap = 32u32;
        let height = images.iter().map(GrayImage::height).max().unwrap_or(1);
        let gaps = gap * u32::try_from(images.len().saturating_sub(1)).unwrap_or(0);
        let width = images
            .iter()
            .map(GrayImage::width)
            .sum::<u32>()
            .saturating_add(gaps);
        let mut canvas = GrayImage::from_pixel(width.max(1), height.max(1), Luma([255]));
        let mut x = 0i64;
        for image in images {
            imageops::overlay(&mut canvas, image, x, 0);
            x += i64::from(image.width()) + i64::from(gap);
        }
        canvas
    }

    #[test]
    fn classifies_otpauth_web_javascript_and_plain_text() {
        let otpauth = qr_payload_outcome(OTPAUTH);
        let expected_otp = format!("otp add {OTPAUTH}");
        assert_eq!(
            otpauth.replace_query.as_deref(),
            Some(expected_otp.as_str())
        );
        assert!(!otpauth.close_launcher);
        assert!(otpauth.open_url.is_none());
        assert!(otpauth.copy_text.is_none());
        assert_eq!(
            otpauth.toast.as_deref(),
            Some("Detected 2FA QR — press Enter to add to TOTP Vault")
        );

        let https = qr_payload_outcome(GITHUB);
        assert_eq!(https.open_url.as_deref(), Some(GITHUB));
        assert_eq!(https.copy_text.as_deref(), Some(GITHUB));
        assert!(https.close_launcher);
        assert!(https.replace_query.is_none());
        assert_eq!(https.toast.as_deref(), Some("Scanned & opened QR URL"));

        let http = qr_payload_outcome("http://example.com/spark");
        assert_eq!(http.open_url.as_deref(), Some("http://example.com/spark"));
        assert_eq!(http.copy_text.as_deref(), Some("http://example.com/spark"));

        for unsafe_url in [
            "javascript:alert(1)",
            "JAVASCRIPT:alert(document.cookie)",
            "data:text/html,hi",
            "file:///etc/passwd",
        ] {
            let outcome = qr_payload_outcome(unsafe_url);
            assert!(
                outcome.open_url.is_none(),
                "{unsafe_url} must not be opened"
            );
            assert_eq!(outcome.copy_text.as_deref(), Some(unsafe_url));
            assert!(outcome.close_launcher);
            assert!(outcome.replace_query.is_none());
        }

        let plain = qr_payload_outcome("hello spark");
        assert_eq!(plain.copy_text.as_deref(), Some("hello spark"));
        assert!(plain.open_url.is_none());
        assert!(plain.replace_query.is_none());
        assert!(plain.close_launcher);
        assert_eq!(plain.toast.as_deref(), Some("Scanned QR code copied"));
    }

    #[test]
    fn screen_ocr_prefers_otpauth_and_keeps_substantial_text() {
        let handoff = screen_ocr_outcome("Quarterly revenue was 42 million", &[OTPAUTH.to_owned()]);
        let expected_otp = format!("otp add {OTPAUTH}");
        assert_eq!(
            handoff.replace_query.as_deref(),
            Some(expected_otp.as_str())
        );
        assert!(!handoff.close_launcher);
        assert_eq!(
            handoff.toast.as_deref(),
            Some("Detected 2FA QR code — press Enter to save to TOTP Vault")
        );

        let text = "Quarterly revenue was 42 million";
        let kept = screen_ocr_outcome(text, &[GITHUB.to_owned()]);
        assert_eq!(kept.copy_text.as_deref(), Some(text));
        assert!(kept.open_url.is_none());
        assert!(kept.close_launcher);
        let chars = text.chars().count();
        let expected_toast = format!("OCR copied {chars} chars");
        assert_eq!(kept.toast.as_deref(), Some(expected_toast.as_str()));

        let opened = screen_ocr_outcome("   ", &[GITHUB.to_owned()]);
        assert_eq!(opened.open_url.as_deref(), Some(GITHUB));
        assert_eq!(opened.copy_text.as_deref(), Some(GITHUB));
        assert!(opened.close_launcher);
    }

    #[test]
    fn oversized_file_is_rejected_before_decode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("huge.bin");
        let file = std::fs::File::create(&path).expect("create");
        file.set_len(MAX_QR_IMAGE_BYTES as u64 + 1)
            .expect("set len");
        drop(file);
        let err = decode_qr_from_file(&path)
            .expect_err("oversized file")
            .to_string();
        assert!(
            err.contains(&(MAX_QR_IMAGE_BYTES as u64).to_string()),
            "{err}"
        );
        assert!(err.contains("byte"), "{err}");
    }

    #[test]
    fn pixel_bomb_is_rejected_before_decode() {
        let width = 10_000u32;
        let height = 8_000u32;
        let bytes = pixel_bomb_png(width, height);
        let err = decode_qr_from_image_bytes(&bytes)
            .expect_err("pixel bomb bytes")
            .to_string();
        assert!(err.contains("10000x8000"), "{err}");
        assert!(err.contains("pixel"), "{err}");

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("bomb.png");
        std::fs::write(&path, &bytes).expect("write bomb");
        let err = decode_qr_from_file(&path)
            .expect_err("pixel bomb file")
            .to_string();
        assert!(err.contains("10000x8000"), "{err}");
        assert!(err.contains(&MAX_QR_PIXELS.to_string()), "{err}");
    }

    fn pixel_bomb_png(width: u32, height: u32) -> Vec<u8> {
        let mut ihdr = [0u8; 13];
        ihdr[0..4].copy_from_slice(&width.to_be_bytes());
        ihdr[4..8].copy_from_slice(&height.to_be_bytes());
        ihdr[8] = 8;
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend(png_chunk(b"IHDR", &ihdr));
        png.extend(png_chunk(b"IDAT", &[]));
        png.extend(png_chunk(b"IEND", &[]));
        png
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut chunk = Vec::with_capacity(12 + data.len());
        let len = u32::try_from(data.len()).expect("chunk len");
        chunk.extend_from_slice(&len.to_be_bytes());
        chunk.extend_from_slice(kind);
        chunk.extend_from_slice(data);
        chunk.extend_from_slice(&png_crc(&[kind, data]).to_be_bytes());
        chunk
    }

    fn png_crc(parts: &[&[u8]]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for part in parts {
            for &byte in *part {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
        }
        !crc
    }

    #[test]
    fn metadata_and_global_queries() {
        assert_eq!(META.id, "ocr-qr");
        assert_eq!(META.name, "Screen OCR & QR Scanner");
        assert_eq!(
            META.description,
            "Offline screen OCR and pure-Rust QR scanning from screenshot, clipboard, or image files"
        );
        assert_eq!(META.trigger, "ocr");
        assert_eq!(META.icon_key, "qrcode");
        assert_eq!(META.accent_hex, "#06B6D4");
        assert_eq!(META.category, "Utilities");
        assert_eq!(
            META.placeholder,
            "Capture screen OCR, scan QR code from screen/clipboard/image"
        );
        assert_eq!(META.debounce_ms, 20);
        let plugin = OcrQrPlugin::new();
        assert_eq!(BuiltinPlugin::meta(&plugin).id, "ocr-qr");
        for phrase in GLOBAL_QUERIES {
            assert!(plugin.matches_global_query(phrase), "{phrase}");
            assert!(
                plugin.matches_global_query(&format!("  {phrase}  ")),
                "{phrase}"
            );
        }
        assert!(plugin.matches_global_query("OCR"));
        assert!(plugin.matches_global_query("Scan QR"));
        assert!(plugin.matches_global_query("QR SCAN"));
        for phrase in [
            "hello world",
            "",
            "   ",
            "qr",
            "二维码",
            "scan qr code",
            "screenshot",
            "ocr please",
        ] {
            assert!(!plugin.matches_global_query(phrase), "{phrase}");
        }
    }

    #[tokio::test]
    async fn selected_image_actions_are_boosted() {
        let dir = tempfile::tempdir().expect("tempdir");
        let image = dir.path().join("shot.PNG");
        let jpeg = PathBuf::from("photo.JPEG");
        let notes = dir.path().join("notes.txt");
        std::fs::write(&image, encode_png(render_qr(GITHUB, false))).expect("write");
        std::fs::write(&notes, "hello").expect("write notes");
        let plugin = OcrQrPlugin::new();
        plugin.set_active_context(
            Some(dir.path().to_path_buf()),
            vec![notes.clone(), jpeg.clone(), PathBuf::from("shot.PNG")],
        );
        let cloned = plugin.clone();
        let items = cloned.run_query(&query(None, "ocr"), &cancel()).await;
        assert!(
            items.len() >= 6,
            "{:?}",
            items.iter().map(|item| &item.title).collect::<Vec<_>>()
        );
        assert_eq!(items[0].title, "Scan QR Code in photo.JPEG");
        let resolved = dir.path().join("photo.JPEG");
        let resolved_text = resolved.to_string_lossy().into_owned();
        assert_eq!(
            plugin_action(&items[0]),
            ("scan_file_qr", resolved_text.as_str())
        );
        assert_eq!(items[0].path.as_deref(), Some(resolved_text.as_str()));
        assert_eq!(items[1].title, "OCR Text from photo.JPEG");
        assert_eq!(plugin_action(&items[1]).0, "ocr_file");
        assert_eq!(items[2].title, "Scan QR Code in shot.PNG");
        assert_eq!(items[3].title, "OCR Text from shot.PNG");
        assert!(items[2].score > items[4].score);
        assert_eq!(items[4].title, "Screen OCR (Capture Region & Copy Text)");
        assert_eq!(plugin_action(&items[4]).0, "screen_ocr");
        assert!(
            items
                .iter()
                .any(|item| item.title == "Scan QR Code from Screen")
        );
        assert!(
            items
                .iter()
                .any(|item| item.title == "Scan QR Code from Clipboard Image")
        );
        assert!(items.iter().any(|item| item.title == "OCR Clipboard Image"));
        assert!(items.iter().all(|item| !item.title.contains("notes.txt")));

        let triggered = plugin.run_query(&query(Some("ocr"), ""), &cancel()).await;
        assert_eq!(triggered[0].title, "Scan QR Code in photo.JPEG");
        let unrelated = plugin
            .run_query(&query(None, "hello world"), &cancel())
            .await;
        assert!(unrelated.is_empty());
        let other_trigger = plugin.run_query(&query(Some("hash"), ""), &cancel()).await;
        assert!(other_trigger.is_empty());

        for name in [
            "a.png", "b.jpg", "c.jpeg", "d.webp", "e.bmp", "f.tiff", "g.gif",
        ] {
            assert!(is_image_path(Path::new(name)), "{name}");
        }
        assert!(!is_image_path(Path::new("notes.txt")));
        assert!(!is_image_path(Path::new("archive.zip")));
    }

    #[tokio::test]
    async fn scan_file_qr_applies_payload_outcomes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plugin = OcrQrPlugin::new();
        let cases = [
            (OTPAUTH, false),
            (GITHUB, false),
            ("javascript:alert(1)", false),
            ("plain spark note", false),
        ];
        for (payload, inverted) in cases {
            let path = dir
                .path()
                .join(format!("{:x}.png", fnv(payload.as_bytes())));
            std::fs::write(&path, encode_png(render_qr(payload, inverted))).expect("write");
            let outcome = plugin
                .run_execute("scan_file_qr", &path.to_string_lossy(), &cancel())
                .await
                .expect("scan");
            let expected = qr_payload_outcome(payload);
            assert_eq!(outcome, expected, "{payload}");
        }

        let missing = plugin
            .run_execute(
                "scan_file_qr",
                &dir.path().join("missing.png").to_string_lossy(),
                &cancel(),
            )
            .await
            .expect_err("missing file");
        assert!(!missing.to_string().is_empty());
        let rejected = plugin
            .run_execute("scan_file_qr", "notes.txt", &cancel())
            .await
            .expect_err("not an image");
        assert!(rejected.to_string().contains("image"));
    }

    fn fnv(bytes: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
}
