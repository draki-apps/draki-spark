//! Screen capture, file OCR, and QR routing.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_copy, fuzzy_score, outcome_toast,
};

use super::decode::{decode_qr_bytes, sanitize_decoded_text};
use super::route::route_payload;

struct OcrQr;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    let terms = input.terms.trim();
    let folded = terms.to_lowercase();
    let global_hit = matches!(
        folded.as_str(),
        "ocr"
            | "scan qr"
            | "qr scan"
            | "scan qrcode"
            | "扫码"
            | "扫二维码"
            | "识字"
            | "识别文字"
            | "截屏识字"
            | "截图扫码"
    );
    if !triggered && !global_hit {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let qr_bias = prefers_qr(&folded);
    let mut items = vec![row(
        "capture",
        "Capture Screen Region",
        "Drag to select a screen region for OCR text extraction or QR decoding",
        "Screen",
        2_000,
        "capture",
        "",
    )];
    for path in context
        .selected_files
        .iter()
        .filter(|path| is_ocr_image(path))
        .take(8)
    {
        let (ocr_score, qr_score) = if qr_bias {
            (1_400, 1_550)
        } else {
            (1_500, 1_400)
        };
        items.push(row(
            &format!("file:{path}"),
            "OCR Image",
            path,
            "OCR",
            ocr_score,
            "ocr-file",
            path,
        ));
        if is_qr_image(path) {
            items.push(row(
                &format!("qr:{path}"),
                "Scan QR Code",
                path,
                "QR",
                qr_score,
                "qr-file",
                path,
            ));
        }
    }

    if triggered && !terms.is_empty() {
        let filtered: Vec<ResultItem> = items
            .iter()
            .filter_map(|candidate| {
                let badge = candidate.badge.as_deref().unwrap_or("");
                let matched = fuzzy_score(terms, &[&candidate.title, &candidate.subtitle, badge])?;
                let mut cloned = candidate.clone();
                cloned.score += matched;
                Some(cloned)
            })
            .collect();
        if !filtered.is_empty() {
            items = filtered;
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    if input.limit > 0 {
        items.truncate(usize::try_from(input.limit).unwrap_or(items.len()));
    }
    Ok(items)
}

fn prefers_qr(folded: &str) -> bool {
    folded.contains("qr") || folded.contains("码")
}

fn row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    score: i64,
    action: &str,
    payload: &str,
) -> ResultItem {
    let secondary_actions = if payload.is_empty() {
        Vec::new()
    } else {
        vec![action_copy("copy-path", payload)]
    };
    ResultItem {
        id: format!("ocr-qr:{id}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "scan".into(),
        badge: Some(badge.into()),
        path: (!payload.is_empty()).then(|| payload.into()),
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: ItemAction {
            id: action.into(),
            label: title.into(),
            shortcut_hint: "↩".into(),
            icon_key: Some("scan".into()),
            kind: ActionKind::PluginExecute,
            target: payload.into(),
            app_name: None,
        },
        secondary_actions,
        control: None,
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    match action_id {
        "capture" => execute_capture(host),
        "ocr-file" => execute_ocr_file(host, payload),
        "qr-file" => execute_qr_file(host, payload),
        other => Err(format!("unsupported ocr action `{other}`")),
    }
}

fn execute_capture(host: &impl HostApi) -> Result<ActionOutcome, String> {
    let captured = host.capture_screen_region()?;
    let Some(path) = captured
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty())
    else {
        return Ok(outcome_toast(
            "Capture cancelled — drag to select a screen region",
        ));
    };
    if host.is_canceled() {
        return Err("cancelled".into());
    }
    let bytes = host.fs_read_bytes(&path).unwrap_or_default();
    if let Ok(codes) = decode_qr_bytes(&bytes)
        && let Some(code) = codes.first()
    {
        return Ok(route_payload(code));
    }
    let raw_text = host.ocr_recognize(&path)?;
    let clean_text = sanitize_decoded_text(&raw_text);
    if clean_text.is_empty() {
        if bytes.is_empty() {
            return Ok(outcome_toast(
                "Captured region was empty — select a visible screen area and try again",
            ));
        }
        return Ok(outcome_toast(
            "No text or QR code recognized in selection — try zooming in on higher-contrast text",
        ));
    }
    Ok(copied_ocr_outcome(&clean_text))
}

fn execute_ocr_file(host: &impl HostApi, payload: &str) -> Result<ActionOutcome, String> {
    let path = payload.trim();
    if path.is_empty() {
        return Ok(outcome_toast(
            "No image selected — select an image file first",
        ));
    }
    let raw_text = host.ocr_recognize(path)?;
    let clean_text = sanitize_decoded_text(&raw_text);
    if clean_text.is_empty() {
        Ok(outcome_toast(
            "No text recognized in image — ensure text is legible and OCR language support is enabled",
        ))
    } else {
        Ok(copied_ocr_outcome(&clean_text))
    }
}

fn execute_qr_file(host: &impl HostApi, payload: &str) -> Result<ActionOutcome, String> {
    let path = payload.trim();
    if path.is_empty() {
        return Ok(outcome_toast(
            "No image selected — select a PNG, JPEG, or WebP image containing a QR code",
        ));
    }
    let bytes = host.fs_read_bytes(path)?;
    if bytes.is_empty() {
        return Ok(outcome_toast(
            "Selected image file is empty — choose a valid PNG, JPEG, or WebP image",
        ));
    }
    let codes = decode_qr_bytes(&bytes)?;
    Ok(match codes.first() {
        Some(code) => route_payload(code),
        None => outcome_toast(
            "No QR code found in image — ensure the full QR square and quiet border are visible",
        ),
    })
}

fn copied_ocr_outcome(text: &str) -> ActionOutcome {
    let chars = text.chars().count();
    ActionOutcome {
        close_launcher: true,
        toast: Some(format!("Copied recognized text ({chars} chars)")),
        copy_text: Some(text.to_owned()),
        open_url: None,
        replace_query: None,
        refresh_results: false,
    }
}

fn is_ocr_image(path: &str) -> bool {
    [
        ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tiff", ".tif", ".heic",
    ]
    .iter()
    .any(|ext| ends_with_ascii_ci(path, ext))
}

fn is_qr_image(path: &str) -> bool {
    [".png", ".jpg", ".jpeg", ".webp", ".bmp"]
        .iter()
        .any(|ext| ends_with_ascii_ci(path, ext))
}

fn ends_with_ascii_ci(text: &str, suffix: &str) -> bool {
    text.len() >= suffix.len()
        && text.as_bytes()[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
}

impl SparkGuestPlugin for OcrQr {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "ocr-qr".into(),
            name: "OCR & QR".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Recognize screen text and route QR codes".into(),
            default_trigger: "ocr".into(),
            icon_key: "scan".into(),
            accent_hex: "#22C55E".into(),
            placeholder: "Capture a region, OCR a file, or scan a QR code".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(OcrQr);
