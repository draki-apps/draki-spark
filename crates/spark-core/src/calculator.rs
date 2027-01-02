//! Numbat-backed calculator results for the launcher query box.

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

    /// Evaluates `expr` (optionally prefixed with a single leading `=`) when it is more than a single plain word.
    pub fn evaluate(&self, expr: &str) -> Option<SearchItem> {
        let trimmed = expr.trim();
        let expr = trimmed.strip_prefix('=').map_or(trimmed, str::trim);
        if expr.is_empty() || expr.starts_with('=') || is_plain_word(expr) {
            return None;
        }
        let formatted = self.render(expr)?;
        Some(calculator_item(expr, &formatted))
    }

    fn render(&self, expr: &str) -> Option<String> {
        let mut context = {
            let guard = self.base.lock().expect("calculator mutex poisoned");
            guard.clone()
        };
        let (statements, result) = context.interpret(expr, CodeSource::Text).ok()?;
        if !matches!(result, InterpreterResult::Value(_)) {
            return None;
        }
        let markup: Markup = result.to_markup(
            statements.last(),
            context.dimension_registry(),
            false,
            false,
            &FormatOptions::default(),
        );
        first_line(&markup.to_string())
    }
}

impl Default for CalculatorEngine {
    fn default() -> Self {
        Self::new()
    }
}

fn is_plain_word(input: &str) -> bool {
    let mut chars = input.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    is_word_char(first) && chars.all(is_word_char)
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '\''
}

fn first_line(rendered: &str) -> Option<String> {
    rendered
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToOwned::to_owned)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> CalculatorEngine {
        CalculatorEngine::new()
    }

    fn assert_send_sync<T: Send + Sync>() {}

    fn leading_number(text: &str) -> f64 {
        let token = text.split_whitespace().next().unwrap_or(text);
        let mut end = token.len();
        for (index, ch) in token.char_indices() {
            if !ch.is_ascii_digit() && ch != '.' && ch != '-' && ch != '+' {
                end = index;
                break;
            }
        }
        token[..end]
            .parse()
            .unwrap_or_else(|_| panic!("no number in {text}"))
    }

    #[test]
    fn engine_is_send_and_sync() {
        assert_send_sync::<CalculatorEngine>();
    }

    #[test]
    fn evaluates_arithmetic_units_functions_and_bases() {
        let engine = engine();
        let sum = engine.evaluate("  2+2 ").unwrap();
        assert_eq!(sum.kind, ItemKind::Calculator);
        assert_eq!(sum.icon_key, "calc");
        assert_eq!(sum.score, 10_000);
        assert!((leading_number(&sum.title) - 4.0).abs() < 1e-9);
        assert_eq!(sum.subtitle, format!("2+2 = {}", sum.title));
        assert_eq!(sum.autocomplete.as_deref(), Some(sum.title.as_str()));
        assert_eq!(sum.secondary_actions[0].label, "Copy Result");
        assert_eq!(sum.secondary_actions[1].label, "Paste Result");
        assert!(matches!(sum.primary_action, ItemAction::CopyText { .. }));
        assert!(matches!(
            sum.secondary_actions[1].action,
            ItemAction::PasteText { .. }
        ));

        let root = engine.evaluate("sqrt(144)").unwrap();
        assert!((leading_number(&root.title) - 12.0).abs() < 1e-9);

        let sine = engine.evaluate("sin(pi/2)").unwrap();
        assert!((leading_number(&sine.title) - 1.0).abs() < 1e-6);

        let miles = engine.evaluate("10 km to miles").unwrap();
        assert!(miles.title.to_lowercase().contains("mi"), "{}", miles.title);
        assert!((leading_number(&miles.title) - 6.21371).abs() < 0.01);

        let percent = engine.evaluate("50%").unwrap();
        let number = leading_number(&percent.title);
        let valid_decimal = (number - 0.5).abs() < 1e-6 && !percent.title.contains('%');
        let valid_percent = (number - 50.0).abs() < 1e-6 && percent.title.contains('%');
        assert!(valid_decimal || valid_percent, "{}", percent.title);

        let hex = engine.evaluate("0x10").unwrap();
        assert!((leading_number(&hex.title) - 16.0).abs() < 1e-9);
        let bits = engine.evaluate("0b1010").unwrap();
        assert!((leading_number(&bits.title) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn evaluates_optional_leading_equals_prefix_cleanly() {
        let engine = engine();
        let eq_sum = engine.evaluate("=2+2").unwrap();
        assert_eq!(eq_sum.id, "calc:2+2");
        assert!((leading_number(&eq_sum.title) - 4.0).abs() < 1e-9);
        assert_eq!(eq_sum.subtitle, format!("2+2 = {}", eq_sum.title));

        let spaced = engine.evaluate("  =  10 km to miles  ").unwrap();
        assert!((leading_number(&spaced.title) - 6.21371).abs() < 0.01);

        let fn_expr = engine.evaluate("=sqrt(144)").unwrap();
        assert!((leading_number(&fn_expr.title) - 12.0).abs() < 1e-9);

        for rejected in ["=", "  =  ", "==2+2", "=hello"] {
            assert!(engine.evaluate(rejected).is_none(), "{rejected}");
        }
    }

    #[test]
    fn ignores_plain_words_and_does_not_leak_bindings() {
        let engine = engine();
        for ignored in ["", "   ", "hello", "sqrt", "pi", "km", "don't"] {
            assert!(engine.evaluate(ignored).is_none(), "{ignored}");
        }
        assert!(engine.evaluate("let secret = 42").is_none());
        assert!(engine.evaluate("secret + 0").is_none());
        assert!(engine.evaluate("hello world").is_none());
        assert!(engine.evaluate("2+2").is_some());
    }
}
