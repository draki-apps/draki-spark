//! PDF merge, text extraction, and PNG export via `host.pdf_op`.

use std::path::Path;

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_reveal, non_clobber_path_in, outcome_toast,
};

use super::pages::{MAX_MERGE_FILES, MAX_PDF_INPUT_BYTES, PageRangeError, page_spec_from_text};

struct PdfTools;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let selected = context
        .selected_files
        .iter()
        .filter(|path| path.to_ascii_lowercase().ends_with(".pdf"))
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    if selected.len() > MAX_MERGE_FILES {
        return Err(format!("select at most {MAX_MERGE_FILES} PDFs"));
    }
    for path in &selected {
        let stat = host.fs_stat(path)?;
        if !stat.is_file || stat.size > MAX_PDF_INPUT_BYTES {
            return Err(format!("{path} exceeds the 256 MiB PDF limit"));
        }
    }
    let spec = match page_spec_from_text(&input.terms) {
        Ok(spec) => spec,
        Err(PageRangeError) => return Err("page range must look like 1-3,5".into()),
    };
    let directory = Path::new(&selected[0]).parent().unwrap_or(Path::new("."));
    let mut items = Vec::new();
    if selected.len() >= 2 {
        let output =
            non_clobber_path_in(directory, "Merged", Some("pdf"), |path| exists(host, path));
        items.push(row(
            "merge",
            "Merge PDFs",
            &format!("{} files", selected.len()),
            "Merge",
            2_000,
            &output,
            &serde_json::json!({
                "inputs": selected,
                "output": output.display().to_string(),
            })
            .to_string(),
        ));
    }
    if let Some(path) = selected.first() {
        let stem = Path::new(path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "document".into());
        let text_path = non_clobber_path_in(directory, &stem, Some("txt"), |candidate| {
            exists(host, candidate)
        });
        items.push(row(
            "extract-text",
            "Extract Text",
            "Falls back to OCR when the page has little text",
            "Text",
            1_800,
            &text_path,
            &serde_json::json!({ "path": path, "output": text_path.display().to_string() })
                .to_string(),
        ));
        let pages_dir =
            non_clobber_path_in(directory, &format!("{stem}_pages"), None, |candidate| {
                exists(host, candidate)
            });
        items.push(row(
            "export-png",
            "Export Pages as PNG",
            &spec.clone().unwrap_or_else(|| "all".into()),
            "PNG",
            1_600,
            &pages_dir,
            &serde_json::json!({
                "path": path,
                "pages": spec.unwrap_or_else(|| "all".into()),
                "output_dir": pages_dir.display().to_string(),
            })
            .to_string(),
        ));
    }
    Ok(items)
}

fn row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    score: i64,
    path: &Path,
    payload: &str,
) -> ResultItem {
    let path_text = path.display().to_string();
    ResultItem {
        id: format!("pdf-tools:{id}:{path_text}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "file".into(),
        badge: Some(badge.into()),
        path: Some(path_text.clone()),
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: ItemAction {
            id: id.into(),
            label: title.into(),
            shortcut_hint: "↩".into(),
            icon_key: Some("file".into()),
            kind: ActionKind::PluginExecute,
            target: payload.into(),
            app_name: None,
        },
        secondary_actions: vec![action_reveal("reveal", path_text)],
        control: None,
    }
}

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    let value: serde_json::Value = serde_json::from_str(payload).map_err(|err| err.to_string())?;
    let toast = match action_id {
        "merge" => {
            let inputs = string_list(value.get("inputs"))?;
            if inputs.len() < 2 || inputs.len() > MAX_MERGE_FILES {
                return Err("merge needs 2 to 64 PDFs".into());
            }
            for path in &inputs {
                check_pdf(host, path)?;
            }
            let output = value
                .get("output")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            host.pdf_op(
                "merge",
                &serde_json::json!({ "inputs": inputs, "output": output }).to_string(),
            )?;
            format!("Merged into {}", Path::new(output).display())
        }
        "extract-text" => extract_text(host, &value)?,
        "export-png" => {
            let path = required(&value, "path")?;
            check_pdf(host, path)?;
            let pages = value
                .get("pages")
                .and_then(|item| item.as_str())
                .unwrap_or("all");
            let output_dir = required(&value, "output_dir")?;
            let count = host.pdf_op(
                "export-png",
                &serde_json::json!({ "path": path, "pages": pages, "output_dir": output_dir })
                    .to_string(),
            )?;
            format!("Exported {count} page(s)")
        }
        other => return Err(format!("unsupported pdf action `{other}`")),
    };
    let mut outcome = outcome_toast(toast);
    outcome.close_launcher = true;
    Ok(outcome)
}

fn extract_text(host: &impl HostApi, value: &serde_json::Value) -> Result<String, String> {
    let path = required(value, "path")?;
    check_pdf(host, path)?;
    let output = required(value, "output")?;
    let text = host.pdf_op(
        "extract-text",
        &serde_json::json!({ "path": path }).to_string(),
    )?;
    let body = if text.chars().filter(|ch| !ch.is_whitespace()).count() < 20 {
        host.ocr_recognize(path)?
    } else {
        text
    };
    host.fs_write_bytes(output, body.as_bytes(), false)?;
    Ok(format!(
        "Wrote {}",
        Path::new(output)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(output)
    ))
}

fn check_pdf(host: &impl HostApi, path: &str) -> Result<(), String> {
    let stat = host.fs_stat(path)?;
    if !stat.is_file
        || stat.size > MAX_PDF_INPUT_BYTES
        || !path.to_ascii_lowercase().ends_with(".pdf")
    {
        return Err(format!(
            "{path} is over the 256 MiB PDF limit or is not a PDF"
        ));
    }
    Ok(())
}

fn required<'a>(value: &'a serde_json::Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("missing {key}"))
}

fn string_list(value: Option<&serde_json::Value>) -> Result<Vec<String>, String> {
    value
        .and_then(|item| item.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(|| "missing inputs".into())
}

fn exists(host: &impl HostApi, path: &Path) -> bool {
    host.fs_stat(&path.display().to_string())
        .is_ok_and(|stat| stat.exists)
}

impl SparkGuestPlugin for PdfTools {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "pdf-tools".into(),
            name: "PDF Tools".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Merge PDFs, extract text, and export pages as PNG".into(),
            default_trigger: "pdf".into(),
            icon_key: "file".into(),
            accent_hex: "#EF4444".into(),
            placeholder: "Merge, extract text, or export pages (1-3,5)".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(PdfTools);
