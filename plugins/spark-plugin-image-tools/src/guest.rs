//! Guest entry for image scan, conversion, resize, and PDF export.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use image::ImageReader;
use spark_plugin_guest::{
    ActionOutcome, FsStat, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
    non_clobber_path_in, outcome_toast,
};

use super::limits::validate_dimensions;
use super::ops::{ImageOperation, MAX_BATCH_IMAGES, encode_image, is_image_path, items_for};
use super::pdf::{PdfPage, build_pdf};
use super::warp::rectify;

struct ImageTools;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let paths = context
        .selected_files
        .iter()
        .map(PathBuf::from)
        .filter(|path| is_image_path(path))
        .take(MAX_BATCH_IMAGES)
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let _ = input;
    Ok(items_for(&paths))
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    let Some(operation) = ImageOperation::from_action(action_id) else {
        return Err(format!("unsupported image action `{action_id}`"));
    };
    let paths = payload
        .lines()
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    if paths.is_empty() || paths.len() > MAX_BATCH_IMAGES {
        return Err("select between 1 and 64 images".into());
    }
    if operation == ImageOperation::ToPdf {
        return export_pdf(host, &paths);
    }
    let mut written = Vec::new();
    for path in &paths {
        let image = load_limited(host, path)?;
        let rendered = if matches!(
            operation,
            ImageOperation::ScanColor | ImageOperation::ScanBw | ImageOperation::ScanNoRed
        ) {
            rectify(&operation.render(image))
        } else {
            operation.render(image)
        };
        let extension = operation.output_extension(path);
        let bytes = encode_image(&rendered, extension, operation.jpeg_quality())?;
        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        let stem = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".into());
        let output = non_clobber_path_in(directory, &stem, Some(extension), |candidate| {
            exists(host, candidate)
        });
        host.fs_write_bytes(&output.display().to_string(), &bytes, false)?;
        written.push(output.display().to_string());
    }
    let mut outcome = outcome_toast(format!("Wrote {}", written.join(", ")));
    outcome.close_launcher = true;
    Ok(outcome)
}

fn export_pdf(host: &impl HostApi, paths: &[PathBuf]) -> Result<ActionOutcome, String> {
    let mut pages = Vec::new();
    for path in paths {
        let image = load_limited(host, path)?;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&image)
            .map_err(|err| format!("encode jpeg: {err}"))?;
        pages.push(PdfPage {
            width: image.width(),
            height: image.height(),
            jpeg,
        });
    }
    let pdf = build_pdf(&pages);
    let directory = paths[0].parent().unwrap_or_else(|| Path::new("."));
    let output = non_clobber_path_in(directory, "Images", Some("pdf"), |candidate| {
        exists(host, candidate)
    });
    host.fs_write_bytes(&output.display().to_string(), &pdf, false)?;
    let mut outcome = outcome_toast(format!("Wrote {}", output.display()));
    outcome.close_launcher = true;
    Ok(outcome)
}

pub fn load_limited(host: &impl HostApi, path: &Path) -> Result<image::RgbImage, String> {
    let text = path.display().to_string();
    let stat = host.fs_stat(&text)?;
    if !stat.is_file {
        return Err(format!("{text} is not a file"));
    }
    let bytes = host.fs_read_bytes(&text)?;
    let (width, height) = ImageReader::new(Cursor::new(bytes.as_slice()))
        .with_guessed_format()
        .map_err(|err| err.to_string())?
        .into_dimensions()
        .map_err(|err| err.to_string())?;
    validate_dimensions(width, height, stat.size)?;
    let decoded = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| err.to_string())?
        .decode()
        .map_err(|err| err.to_string())?;
    Ok(decoded.to_rgb8())
}

fn exists(host: &impl HostApi, path: &Path) -> bool {
    host.fs_stat(&path.display().to_string())
        .unwrap_or(FsStat {
            exists: false,
            is_dir: false,
            is_file: false,
            size: 0,
            modified_ms: 0,
        })
        .exists
}

impl SparkGuestPlugin for ImageTools {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "image-tools".into(),
            name: "Image Tools".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Scan, convert, resize, strip EXIF, and export images to PDF".into(),
            default_trigger: "img".into(),
            icon_key: "image".into(),
            accent_hex: "#F97316".into(),
            placeholder: "Scan, convert, resize, or export the selected images".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(ImageTools);
