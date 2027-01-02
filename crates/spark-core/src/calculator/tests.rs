use std::borrow::Cow;

use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};

use super::format::{clean_decimal_token, clean_rendered_output};
use super::sanitize::prepare_expression;
use super::*;

fn engine() -> CalculatorEngine {
    CalculatorEngine::new()
}

fn assert_send_sync<T: Send + Sync>() {}

fn leading_number(text: &str) -> f64 {
    let token = text.split_whitespace().next().unwrap_or(text);
    let mut end = token.len();
    for (index, ch) in token.char_indices() {
        if !ch.is_ascii_digit() && ch != '.' && ch != '-' && ch != '+' && ch != 'e' && ch != 'E' {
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

    for rejected in ["=", "  =  ", "==2+2", "＝＝2+2", "=hello"] {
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

#[test]
fn strips_ieee754_display_noise_while_preserving_scientific_and_integer_precision() {
    let engine = engine();
    assert_eq!(engine.evaluate("0.1 + 0.2").unwrap().title, "0.3");
    assert_eq!(engine.evaluate("0.3 - 0.1").unwrap().title, "0.2");
    assert_eq!(engine.evaluate("0.1 * 3").unwrap().title, "0.3");
    assert_eq!(engine.evaluate("0.7 + 0.1").unwrap().title, "0.8");
    assert_eq!(engine.evaluate("1.005 * 100").unwrap().title, "100.5");
    assert_eq!(engine.evaluate("-0.1 - 0.2").unwrap().title, "-0.3");
    assert_eq!(engine.evaluate("0.1 m + 0.2 m").unwrap().title, "0.3 m");

    assert_eq!(
        clean_decimal_token("0.30000000000000004").as_deref(),
        Some("0.3")
    );
    assert_eq!(
        clean_decimal_token("0.19999999999999998").as_deref(),
        Some("0.2")
    );
    assert_eq!(
        clean_decimal_token("100.49999999999999").as_deref(),
        Some("100.5")
    );
    assert_eq!(
        clean_decimal_token("3.0000000000000005e-21").as_deref(),
        Some("3e-21")
    );
    assert_eq!(
        clean_decimal_token("2.9999999999999996e24").as_deref(),
        Some("3e24")
    );

    let tiny = engine.evaluate("1.25e-20").unwrap();
    assert!(
        (leading_number(&tiny.title) - 1.25e-20).abs() < 1e-32,
        "{}",
        tiny.title
    );

    let huge = engine.evaluate("6.02214076e23").unwrap();
    assert!(
        (leading_number(&huge.title) - 6.02214076e23).abs() < 1e12,
        "{}",
        huge.title
    );

    let exact_int = engine.evaluate("2^50").unwrap();
    assert_eq!(exact_int.title, "1125899906842624");

    let ns = engine.evaluate("1000 ps to nanosecond").unwrap();
    assert!(ns.title.contains("1"), "{}", ns.title);
}

#[test]
fn supports_fullwidth_cjk_and_typographic_math_operators() {
    let engine = engine();
    assert_eq!(engine.evaluate("1 ＋ 2").unwrap().title, "3");
    assert_eq!(engine.evaluate("10 － 4").unwrap().title, "6");
    assert_eq!(engine.evaluate("10 − 4").unwrap().title, "6");
    assert_eq!(engine.evaluate("6 × 7").unwrap().title, "42");
    assert_eq!(engine.evaluate("20 ÷ 5").unwrap().title, "4");
    assert_eq!(
        engine.evaluate("（1 ＋ 2）×（10 − 4）÷ 3").unwrap().title,
        "6"
    );
    let fullwidth = engine.evaluate("＝（０.１ ＋ ０.２）× １０").unwrap();
    assert_eq!(fullwidth.title, "3");
    assert_eq!(fullwidth.subtitle, "（０.１ ＋ ０.２）× １０ = 3");
}

#[test]
fn bounds_recursion_depth_rejects_nan_inf_and_recovers_poisoned_lock() {
    let engine = engine();

    let ok_nested = format!("{}42{}", "(".repeat(16), ")".repeat(16));
    assert_eq!(engine.evaluate(&ok_nested).unwrap().title, "42");

    let deep_ascii = format!("{}1{}", "(".repeat(200), ")".repeat(200));
    assert!(engine.evaluate(&deep_ascii).is_none());

    let extreme_ascii = format!("{}1{}", "(".repeat(10_000), ")".repeat(10_000));
    assert!(engine.evaluate(&extreme_ascii).is_none());

    let deep_fullwidth = format!("{}1{}", "（".repeat(80), "）".repeat(80));
    assert!(engine.evaluate(&deep_fullwidth).is_none());

    let unary_flood = format!("{}1", "-".repeat(200));
    assert!(engine.evaluate(&unary_flood).is_none());

    assert!(engine.evaluate("((1 + 2)").is_none());
    assert!(engine.evaluate("(1 + 2))").is_none());

    for non_finite in ["1 / 0", "-1 / 0", "0 / 0", "1e308 * 10", "asin(2)"] {
        assert!(
            engine.evaluate(non_finite).is_none(),
            "expected non-finite `{non_finite}` to return None"
        );
    }

    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = engine.base.lock().unwrap();
        panic!("simulate poisoned calculator mutex");
    }));
    assert_eq!(engine.evaluate("3 + 4").unwrap().title, "7");
}

#[test]
fn lexical_fast_reject_borrows_ascii_and_rejects_non_math_and_incomplete_inputs() {
    for non_math in [
        "safari",
        "visual studio code",
        "annual report",
        "system settings",
        "readme.md",
        "Cargo.toml",
        "设置 深色模式",
        "2 +",
        "10 *",
        "100 /",
        "let x = 10",
        "fn double(x) = x * 2",
        "unit z = 2 m",
        "dimension Foo",
        "struct Foo { a: Scalar }",
        "use prelude",
        "print(42)",
        "ans + 1",
        "_ * 2",
    ] {
        assert!(
            prepare_expression(non_math).is_none(),
            "expected fast-reject on `{non_math}`"
        );
    }

    // Pure ASCII math borrows the input slice with zero intermediate String normalization.
    let (disp, norm) = prepare_expression("  = 10 km to miles ").expect("valid");
    assert_eq!(disp, "10 km to miles");
    assert!(matches!(norm, Cow::Borrowed("10 km to miles")));

    // Word-level unit conversions without digits still pass lexical screening.
    let engine = engine();
    let km_to_m = engine.evaluate("kilometer to meter").expect("km to m");
    assert!(km_to_m.title.contains("1000"), "{}", km_to_m.title);
}

#[test]
fn isolates_sequential_pooled_context_state_and_matches_numbat_oracle() {
    let engine = engine();

    // Multi-statement bindings/functions/units/ans work within a single evaluation
    // yet NEVER leak into subsequent evaluations on the pooled Numbat context.
    assert_eq!(
        engine
            .evaluate("let leak_var = 99\nleak_var + 1")
            .unwrap()
            .title,
        "100"
    );
    assert!(engine.evaluate("leak_var + 1").is_none());

    assert_eq!(
        engine
            .evaluate("fn leak_fn(x) = x * 3\nleak_fn(7)")
            .unwrap()
            .title,
        "21"
    );
    assert!(engine.evaluate("leak_fn(7)").is_none());

    assert_eq!(engine.evaluate("21 + 21").unwrap().title, "42");
    assert!(engine.evaluate("ans + 1").is_none());
    assert!(engine.evaluate("_ + 1").is_none());
    assert_eq!(engine.evaluate("20 + 22\nans + 8").unwrap().title, "50");
    assert!(engine.evaluate("ans").is_none());

    // Exercise >64 distinct unit expressions to verify LRU eviction & worker reuse consistency.
    for km in 1..=80 {
        let query = format!("{km} m + 50 cm to cm");
        let item = engine.evaluate(&query).expect("unit eval");
        assert_eq!(item.title, format!("{} cm", km * 100 + 50));
    }
    // Cached repeat hit returns identical output without incrementing worker eval_count.
    let before_evals = engine.base.lock().unwrap().pool[0].eval_count;
    assert_eq!(
        engine.evaluate("80 m + 50 cm to cm").unwrap().title,
        "8050 cm"
    );
    let after_evals = engine.base.lock().unwrap().pool[0].eval_count;
    assert_eq!(before_evals, after_evals);

    // Scalar fast-path parity check against raw Numbat oracle across tricky precedence cases.
    let options = FormatOptions {
        digit_separator: String::new(),
        significant_digits: 12,
        ..FormatOptions::default()
    };
    for expr in [
        "2 + 3 * 4 - 5",
        "-3^4",
        "(-3)^4",
        "2^3^2",
        "(2^3)^2",
        "2^-3",
        "2**-3",
        "+1 + +2 - -3",
        "50_000 + 1_234",
        "0x10 + 0b1010 + 0o10",
        "1 / 3",
        "2 / 7",
        "0.1 + 0.2",
        "100.00001",
    ] {
        let mut oracle = clone_pristine_context();
        let (stmts, res) = oracle.interpret(expr, CodeSource::Text).unwrap();
        assert!(matches!(res, InterpreterResult::Value(_)));
        let markup = res.to_markup(
            stmts.last(),
            oracle.dimension_registry(),
            false,
            false,
            &options,
        );
        let expected = clean_rendered_output(&markup.to_string()).unwrap();
        let actual = engine.evaluate(expr).unwrap().title;
        assert_eq!(actual, expected, "scalar parity mismatch on `{expr}`");
    }
}
