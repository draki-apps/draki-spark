//! Screen capture, file OCR, and QR routing.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_copy, outcome_copy, outcome_toast,
};

use super::decode::decode_qr_bytes;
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
    let folded = input.terms.trim().to_ascii_lowercase();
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
    let mut items = vec![row(
        "capture",
        "Capture Screen Region",
        "OCR the selection and look for a QR code",
        "Screen",
        2_000,
        "capture",
        "",
    )];
    for path in context
        .selected_files
        .iter()
        .filter(|path| is_image(path))
        .take(8)
    {
        items.push(row(
            &format!("file:{path}"),
            "OCR Image",
            path,
            "OCR",
            1_500,
            "ocr-file",
            path,
        ));
        items.push(row(
            &format!("qr:{path}"),
            "Scan QR Code",
            path,
            "QR",
            1_400,
            "qr-file",
            path,
        ));
    }
    let _ = input;
    Ok(items)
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
    ResultItem {
        id: format!("ocr-qr:{id}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "scan".into(),
        badge: Some(badge.into()),
        path: None,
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
        secondary_actions: vec![action_copy("copy", payload)],
        control: None,
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    match action_id {
        "capture" => {
            let Some(path) = host.capture_screen_region()? else {
                return Ok(outcome_toast("Capture cancelled"));
            };
            let text = host.ocr_recognize(&path)?;
            let bytes = host.fs_read_bytes(&path).unwrap_or_default();
            let codes = decode_qr_bytes(&bytes).unwrap_or_default();
            if let Some(code) = codes.first() {
                return Ok(route_payload(code));
            }
            if text.trim().is_empty() {
                return Ok(outcome_toast("No text recognized"));
            }
            Ok(outcome_copy(text.trim()))
        }
        "ocr-file" => {
            let text = host.ocr_recognize(payload)?;
            if text.trim().is_empty() {
                Ok(outcome_toast("No text recognized"))
            } else {
                Ok(outcome_copy(text.trim()))
            }
        }
        "qr-file" => {
            let bytes = host.fs_read_bytes(payload)?;
            let codes = decode_qr_bytes(&bytes)?;
            codes
                .first()
                .map(|code| route_payload(code))
                .ok_or_else(|| "No QR code found".into())
        }
        other => Err(format!("unsupported ocr action `{other}`")),
    }
}

fn is_image(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"]
        .iter()
        .any(|ext| lower.ends_with(ext))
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
