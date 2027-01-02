//! PDF merge, text extraction, and PNG export via `host.pdf_op`.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_reveal, item_action, outcome_toast,
};

use super::pages::{
    MAX_MERGE_FILES, MAX_PDF_INPUT_BYTES, PageRangeError, page_spec_from_text, parse_page_range,
};
use super::paths::{
    file_name, is_pdf_path, non_clobber_cross_os, parent_dir, pdf_stem, redact_all_paths,
    redact_path, validate_output_path,
};

struct PdfTools;

const GLOBAL_PDF_KEYWORDS: &[&str] = &[
    "pdf",
    "merge pdf",
    "合并pdf",
    "合并",
    "提取文字",
    "转图片",
    "extract text",
    "export png",
];

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let trigger = input.trigger.as_deref().map(str::trim).unwrap_or("");
    let triggered = trigger.eq_ignore_ascii_case("pdf");
    if !trigger.is_empty() && !triggered {
        return Ok(Vec::new());
    }
    let terms = input.terms.trim();
    if !triggered && !matches_global_terms(terms, &input.raw_query) {
        return Ok(Vec::new());
    }
    let context = match host.get_context() {
        Ok(ctx) => ctx,
        Err(_) if triggered => return Ok(vec![select_hint()]),
        Err(_) => return Ok(Vec::new()),
    };
    let selected = context
        .selected_files
        .iter()
        .filter(|path| is_pdf_path(path))
        .cloned()
        .collect::<Vec<_>>();
    if selected.is_empty() {
        return Ok(if triggered {
            vec![select_hint()]
        } else {
            Vec::new()
        });
    }
    if selected.len() > MAX_MERGE_FILES {
        return Err(format!("select at most {MAX_MERGE_FILES} PDFs"));
    }
    for path in &selected {
        let stat = host.fs_stat(path).map_err(|err| redact_path(&err, path))?;
        let name = file_name(path);
        if !stat.exists || !stat.is_file {
            return Err(format!("{name} is not a readable PDF file"));
        }
        if stat.size > MAX_PDF_INPUT_BYTES {
            return Err(format!("{name} exceeds the 256 MiB PDF limit"));
        }
    }
    let spec = match page_spec_from_text(terms) {
        Ok(spec) => spec,
        Err(PageRangeError) => return Err("page range must look like 1-3,5".into()),
    };
    let directory = parent_dir(&selected[0]);
    let mut items = Vec::new();
    if selected.len() >= 2 {
        let output = non_clobber_cross_os(directory, "Merged", Some("pdf"), |candidate| {
            exists(host, candidate)
        });
        items.push(row(
            "merge",
            "Merge PDFs",
            &format!("{} files → {}", selected.len(), file_name(&output)),
            "Merge",
            2_000,
            &output,
            &serde_json::json!({
                "inputs": selected,
                "output": output,
            })
            .to_string(),
        ));
    }
    if let Some(path) = selected.first() {
        let stem = pdf_stem(path);
        let text_path = non_clobber_cross_os(directory, &stem, Some("txt"), |candidate| {
            exists(host, candidate)
        });
        items.push(row(
            "extract-text",
            "Extract Text",
            "Falls back to OCR when the page has little text",
            "Text",
            1_800,
            &text_path,
            &serde_json::json!({ "path": path, "output": text_path }).to_string(),
        ));
        let pages_dir =
            non_clobber_cross_os(directory, &format!("{stem}_pages"), None, |candidate| {
                exists(host, candidate)
            });
        let page_label = spec.unwrap_or_else(|| "all".into());
        let export_score = if page_label == "all" { 1_600 } else { 2_100 };
        items.push(row(
            "export-png",
            "Export Pages as PNG",
            &page_label,
            "PNG",
            export_score,
            &pages_dir,
            &serde_json::json!({
                "path": path,
                "pages": page_label,
                "output_dir": pages_dir,
            })
            .to_string(),
        ));
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    Ok(limit_items(items, input.limit))
}

fn select_hint() -> ResultItem {
    ResultItem {
        id: "pdf-tools:hint:select".into(),
        title: "Select one or more PDF files".into(),
        subtitle: "Select 1–64 .pdf files in Finder, Explorer, or Files, then type pdf".into(),
        icon_key: "file".into(),
        badge: Some("PDF".into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: item_action("hint", "Hint", "↩", ActionKind::PluginExecute, "{}"),
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    score: i64,
    path_text: &str,
    payload: &str,
) -> ResultItem {
    ResultItem {
        id: format!("pdf-tools:{id}:{path_text}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "file".into(),
        badge: Some(badge.into()),
        path: Some(path_text.to_owned()),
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
        secondary_actions: vec![action_reveal("reveal", path_text.to_owned())],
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
    if action_id == "hint" {
        return Ok(outcome_toast(
            "Select 1–64 .pdf files in your file manager first",
        ));
    }
    let value: serde_json::Value =
        serde_json::from_str(payload).map_err(|_| "invalid pdf action payload".to_owned())?;
    let toast = match action_id {
        "merge" => {
            let inputs = string_list(value.get("inputs"))?;
            if inputs.len() < 2 || inputs.len() > MAX_MERGE_FILES {
                return Err("merge needs 2 to 64 PDFs".into());
            }
            for path in &inputs {
                check_pdf(host, path)?;
            }
            let output = required(&value, "output")?;
            validate_output_path(output)?;
            host.pdf_op(
                "merge",
                &serde_json::json!({ "inputs": inputs, "output": output }).to_string(),
            )
            .map_err(|err| redact_all_paths(&err, &inputs, output))?;
            format!("Merged into {}", file_name(output))
        }
        "extract-text" => extract_text(host, &value)?,
        "export-png" => {
            let path = required(&value, "path")?;
            check_pdf(host, path)?;
            let pages = value
                .get("pages")
                .and_then(|item| item.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("all");
            parse_page_range(pages, u32::MAX)
                .map_err(|_| "page range must look like 1-3,5".to_owned())?;
            let output_dir = required(&value, "output_dir")?;
            validate_output_path(output_dir)?;
            let count = host
                .pdf_op(
                    "export-png",
                    &serde_json::json!({ "path": path, "pages": pages, "output_dir": output_dir })
                        .to_string(),
                )
                .map_err(|err| redact_path(&redact_path(&err, path), output_dir))?;
            format!("Exported {count} page(s) to {}", file_name(output_dir))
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
    validate_output_path(output)?;
    let text = host
        .pdf_op(
            "extract-text",
            &serde_json::json!({ "path": path }).to_string(),
        )
        .map_err(|err| redact_path(&err, path))?;
    let non_ws = text.chars().filter(|ch| !ch.is_whitespace()).count();
    let body = if non_ws < 20 {
        match host.ocr_recognize(path) {
            Ok(ocr) if !ocr.trim().is_empty() => ocr,
            Ok(_) => text,
            Err(_) if non_ws > 0 => text,
            Err(err) => return Err(redact_path(&err, path)),
        }
    } else {
        text
    };
    host.fs_write_bytes(output, body.as_bytes(), false)
        .map_err(|err| redact_path(&err, output))?;
    Ok(format!("Wrote {}", file_name(output)))
}

fn check_pdf(host: &impl HostApi, path: &str) -> Result<(), String> {
    let stat = host.fs_stat(path).map_err(|err| redact_path(&err, path))?;
    if !stat.exists || !stat.is_file || stat.size > MAX_PDF_INPUT_BYTES || !is_pdf_path(path) {
        return Err(format!(
            "{} is over the 256 MiB PDF limit or is not a PDF",
            file_name(path)
        ));
    }
    Ok(())
}

fn matches_global_terms(terms: &str, raw_query: &str) -> bool {
    let probe = if terms.is_empty() {
        raw_query.trim()
    } else {
        terms
    };
    if probe.is_empty() {
        return true;
    }
    let lower = probe.to_ascii_lowercase();
    GLOBAL_PDF_KEYWORDS
        .iter()
        .any(|kw| lower == *kw || lower.contains(kw))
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

fn exists(host: &impl HostApi, path: &str) -> bool {
    host.fs_stat(path).is_ok_and(|stat| stat.exists)
}

fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    if limit > 0 && items.len() > limit {
        items.truncate(limit);
    }
    items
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
