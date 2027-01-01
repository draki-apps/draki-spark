use std::sync::{Mutex, OnceLock};

use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};

use super::PreviewItem;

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
    let trimmed = expr.trim();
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
            "Expression:\n  {trimmed}\n\nResult:\n  {formatted}\n\nTry also:\n  2^16\n  100 km to miles\n  512 MiB in MB\n  sin(pi / 4)"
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
