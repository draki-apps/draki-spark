use std::sync::{Mutex, OnceLock};

use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};

use super::{PreviewEngine, PreviewItem};

pub(super) fn numbat_base() -> &'static Mutex<numbat::Context> {
    static BASE: OnceLock<Mutex<numbat::Context>> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut ctx =
            numbat::Context::new(numbat::module_importer::BuiltinModuleImporter::default());
        let _ = ctx.interpret("use prelude", CodeSource::Internal);
        Mutex::new(ctx)
    })
}

pub fn evaluate_numbat(expr: &str) -> Option<PreviewItem> {
    let raw_trimmed = expr.trim();
    let trimmed = raw_trimmed
        .strip_prefix('=')
        .map(str::trim)
        .unwrap_or(raw_trimmed);
    if trimmed.is_empty()
        || trimmed
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '_' || c == '-')
    {
        return None;
    }
    let mut ctx = {
        let guard = numbat_base().lock().ok()?;
        guard.clone()
    };
    let (stmts, result) = ctx.interpret(trimmed, CodeSource::Text).ok()?;
    if !matches!(result, InterpreterResult::Value(_)) {
        return None;
    }
    let markup = result.to_markup(
        stmts.last(),
        ctx.dimension_registry(),
        false,
        false,
        &FormatOptions::default(),
    );
    let formatted = markup
        .to_string()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_string();
    if formatted == trimmed {
        return None;
    }
    Some(PreviewItem {
        id: "calc:numbat".to_string(),
        title: formatted.clone(),
        subtitle: format!("= {trimmed} · Numbat Engine (WASM)"),
        badge: "Calculator".to_string(),
        icon_key: "calculator".to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: formatted.clone(),
        copy_text: formatted.clone(),
        preview_title: formatted.clone(),
        preview_subtitle: "Numbat Scientific & Unit Calculator".to_string(),
        preview_body: format!(
            "Expression:\n  {trimmed}\n\nResult:\n  {formatted}\n\nTry also:\n  = 128 * 4\n  100 km to miles\n  512 MiB in MB\n  2^16"
        ),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 9_950,
    })
}

impl PreviewEngine {
    pub(super) fn query_calc(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        if let Some(ans) = evaluate_numbat(trimmed) {
            return vec![ans];
        }
        [
            ("= 128 * 4", "512 · Instant arithmetic"),
            (
                "= 100 km to miles",
                "62.1371 mi · Dimensional unit conversion",
            ),
            ("= 512 MiB in MB", "536.871 MB · Binary vs decimal storage"),
            ("= 2^16", "65536 · Powers & scientific math"),
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, (sample, desc))| PreviewItem {
            id: format!("calc:sample:{idx}"),
            title: sample.to_string(),
            subtitle: format!("{desc} · Press Enter to evaluate"),
            badge: "Calculator".to_string(),
            icon_key: "calculator".to_string(),
            swatch_hex: String::new(),
            primary_action: "complete".to_string(),
            payload: sample.to_string(),
            copy_text: sample.to_string(),
            preview_title: "Numbat Calculator".to_string(),
            preview_subtitle: "Pure-Rust dimensional math compiled to WASM".to_string(),
            preview_body: format!("Try `{sample}` to evaluate live via Numbat."),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_400 - (idx as i64 * 15),
        })
        .collect()
    }
}
