//! Numbat-backed calculator results for the launcher query box.

mod format;
mod sanitize;
#[cfg(test)]
mod tests;

use std::sync::Mutex;

use numbat::markup::Markup;
use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};

use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

/// Thread-safe calculator. Each evaluation clones a prelude-loaded context so `let` bindings do not leak.
pub struct CalculatorEngine {
    base: Mutex<numbat::Context>,
}

impl CalculatorEngine {
    /// Loads Numbat's prelude once and reuses that context as the clone source.
    pub fn new() -> Self {
        let mut context =
            numbat::Context::new(numbat::module_importer::BuiltinModuleImporter::default());
        let _ = context.interpret("use prelude", CodeSource::Internal);
        Self {
            base: Mutex::new(context),
        }
    }

    /// Evaluates `expr` (optionally prefixed with a single leading `=` or `＝`)
    /// when it passes nesting/length guards and is more than a single plain word.
    pub fn evaluate(&self, expr: &str) -> Option<SearchItem> {
        let (display_expr, normalized_expr) = sanitize::prepare_expression(expr)?;
        let formatted = self.render(&normalized_expr)?;
        Some(calculator_item(&display_expr, &formatted))
    }

    fn render(&self, expr: &str) -> Option<String> {
        let mut context = {
            let guard = self
                .base
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.clone()
        };
        let (statements, result) = context.interpret(expr, CodeSource::Text).ok()?;
        if !matches!(result, InterpreterResult::Value(_)) {
            return None;
        }
        let options = FormatOptions {
            digit_separator: String::new(),
            significant_digits: 12,
            ..FormatOptions::default()
        };
        let markup: Markup = result.to_markup(
            statements.last(),
            context.dimension_registry(),
            false,
            false,
            &options,
        );
        format::clean_rendered_output(&markup.to_string())
    }
}

impl Default for CalculatorEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn calculator_item(expr: &str, formatted: &str) -> SearchItem {
    let copy = ItemAction::CopyText {
        text: formatted.to_string(),
    };
    let paste = ItemAction::PasteText {
        text: formatted.to_string(),
    };
    SearchItem {
        id: format!("calc:{expr}"),
        title: formatted.to_string(),
        subtitle: format!("{expr} = {formatted}"),
        kind: ItemKind::Calculator,
        icon_key: "calc".to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: Some(formatted.to_string()),
        score: 10_000,
        primary_action: copy,
        secondary_actions: vec![
            NamedAction {
                id: "copy-result".to_string(),
                label: "Copy Result".to_string(),
                shortcut_hint: String::new(),
                action: ItemAction::CopyText {
                    text: formatted.to_string(),
                },
                icon_key: None,
            },
            NamedAction {
                id: "paste-result".to_string(),
                label: "Paste Result".to_string(),
                shortcut_hint: String::new(),
                action: paste,
                icon_key: None,
            },
        ],
        control: None,
    }
}
