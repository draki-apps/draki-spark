//! Zero-allocation lexical fast-reject, CJK/typographic normalization, and structural bounds.

use std::borrow::Cow;

pub(super) const MAX_EXPR_BYTES: usize = 1024;
pub(super) const MAX_NESTING_DEPTH: usize = 64;
pub(super) const MAX_OPERATOR_COUNT: usize = 128;

/// Strips at most one leading `=`/`＝`, fast-rejects plain launcher queries with
/// zero heap allocations, normalizes fullwidth/typographic math characters on demand,
/// and enforces bracket/operator bounds before invoking Numbat.
pub(super) fn prepare_expression(raw: &str) -> Option<(&str, Cow<'_, str>)> {
    let trimmed = raw.trim();
    let (stripped, had_equals_prefix) = match trimmed
        .strip_prefix('=')
        .or_else(|| trimmed.strip_prefix('＝'))
    {
        Some(rest) => (rest.trim(), true),
        None => (trimmed, false),
    };
    if stripped.is_empty()
        || stripped.len() > MAX_EXPR_BYTES
        || stripped.starts_with('=')
        || stripped.starts_with('＝')
        || !may_be_math_query(stripped, had_equals_prefix)
    {
        return None;
    }

    let normalized = normalize_math_chars(stripped);
    let normalized_trimmed = normalized.trim();
    if normalized_trimmed.is_empty()
        || normalized_trimmed.starts_with('=')
        || is_plain_word(normalized_trimmed)
        || is_single_non_value_statement(normalized_trimmed)
        || is_unbound_single_last_result(normalized_trimmed)
        || !passes_structural_bounds(normalized_trimmed)
    {
        return None;
    }

    let trimmed_len = normalized_trimmed.len();
    let final_cow = match normalized {
        Cow::Borrowed(s) => Cow::Borrowed(s.trim()),
        Cow::Owned(s) if s.len() == trimmed_len => Cow::Owned(s),
        Cow::Owned(s) => Cow::Owned(s.trim().to_owned()),
    };
    Some((stripped, final_cow))
}

/// O(1)-space zero-allocation lexical filter rejecting plain app/file/search text
/// that cannot form a valid calculator expression.
pub(super) fn may_be_math_query(stripped: &str, had_equals_prefix: bool) -> bool {
    if is_plain_word(stripped) {
        return false;
    }
    if stripped.chars().any(is_math_signal_char) || had_equals_prefix {
        return true;
    }
    // Multi-word queries with zero digits and zero operator/bracket/currency symbols
    // can only be valid Numbat expressions when using conversion/logic/constant tokens.
    stripped.split_whitespace().any(|tok| {
        matches!(
            tok,
            "to" | "per"
                | "in"
                | "if"
                | "then"
                | "else"
                | "true"
                | "false"
                | "pi"
                | "π"
                | "tau"
                | "τ"
                | "e"
        )
    })
}

fn is_math_signal_char(ch: char) -> bool {
    if ch.is_ascii() {
        return ch.is_ascii_digit()
            || matches!(
                ch,
                '+' | '-'
                    | '*'
                    | '/'
                    | '^'
                    | '%'
                    | '!'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '<'
                    | '>'
                    | '='
                    | '"'
                    | '&'
                    | '|'
                    | '?'
                    | ';'
                    | '$'
            );
    }
    matches!(
        ch,
        '\u{FF10}'..='\u{FF19}'
            | '\u{20A0}'..='\u{20CF}'
            | '\u{00BC}'..='\u{00BE}'
            | '\u{2150}'..='\u{215E}'
            | '＋' | '－' | '−' | '–' | '×' | '✕' | '＊' | '⋅' | '·' | '÷' | '／'
            | '（' | '）' | '［' | '【' | '］' | '】' | '＾' | '％' | '＝'
            | '→' | '➞' | '≤' | '≥' | '≠' | '⩵' | '‰' | '°' | '′' | '″'
            | '£' | '¥' | '฿' | '⁻' | '¹' | '²' | '³' | '⁴' | '⁵' | '⁶' | '⁷' | '⁸' | '⁹'
    )
}

pub(super) fn normalize_math_chars(input: &str) -> Cow<'_, str> {
    if !input.chars().any(needs_math_char_mapping) {
        return Cow::Borrowed(input);
    }
    let mut out = String::with_capacity(input.len());
    let mut in_quotes = false;
    let mut prev_backslash = false;
    for ch in input.chars() {
        if in_quotes {
            out.push(ch);
            if ch == '"' && !prev_backslash {
                in_quotes = false;
            }
            prev_backslash = ch == '\\' && !prev_backslash;
            continue;
        }
        if ch == '"' {
            in_quotes = true;
            prev_backslash = false;
            out.push(ch);
            continue;
        }
        out.push(map_math_char(ch));
    }
    Cow::Owned(out)
}

fn needs_math_char_mapping(ch: char) -> bool {
    !ch.is_ascii() && map_math_char(ch) != ch
}

fn map_math_char(ch: char) -> char {
    match ch {
        '＋' => '+',
        '－' | '−' | '–' => '-',
        '×' | '✕' | '＊' | '⋅' => '*',
        '÷' | '／' => '/',
        '（' => '(',
        '）' => ')',
        '［' | '【' => '[',
        '］' | '】' => ']',
        '＾' => '^',
        '％' => '%',
        '．' => '.',
        '，' => ',',
        '＝' => '=',
        '\u{3000}' => ' ',
        '\u{FF10}'..='\u{FF19}' => {
            let offset = u32::from(ch) - u32::from('\u{FF10}');
            char::from_u32(u32::from('0') + offset).unwrap_or(ch)
        }
        other => other,
    }
}

fn passes_structural_bounds(expr: &str) -> bool {
    let mut stack = [0u8; MAX_NESTING_DEPTH];
    let mut depth = 0usize;
    let mut operator_count = 0usize;
    let mut in_quotes = false;
    let mut prev_backslash = false;
    let mut last_non_ws: Option<char> = None;

    for ch in expr.chars() {
        if in_quotes {
            if ch == '"' && !prev_backslash {
                in_quotes = false;
                last_non_ws = Some('"');
            }
            prev_backslash = ch == '\\' && !prev_backslash;
            continue;
        }
        if ch == '"' {
            in_quotes = true;
            prev_backslash = false;
            last_non_ws = Some('"');
            continue;
        }
        if !ch.is_whitespace() {
            last_non_ws = Some(ch);
        }
        match ch {
            '(' | '[' | '{' => {
                if depth >= MAX_NESTING_DEPTH {
                    return false;
                }
                stack[depth] = match ch {
                    '(' => b')',
                    '[' => b']',
                    _ => b'}',
                };
                depth += 1;
            }
            ')' | ']' | '}' => {
                if depth == 0 || stack[depth - 1] != ch as u8 {
                    return false;
                }
                depth -= 1;
            }
            '+' | '-' | '*' | '/' | '^' | '!' | '%' => {
                operator_count += 1;
                if operator_count > MAX_OPERATOR_COUNT {
                    return false;
                }
            }
            _ => {}
        }
    }

    !in_quotes
        && depth == 0
        && !matches!(
            last_non_ws,
            Some('+' | '-' | '*' | '/' | '^' | '&' | '|' | '<' | '>' | '=' | ':' | ',')
        )
}

/// Single-statement declarations/imports/procedures (`let x = 1`, `fn f(x) = x`,
/// `print(1)`) produce `InterpreterResult::Continue` rather than a `Value`.
fn is_single_non_value_statement(expr: &str) -> bool {
    if expr.contains('\n') || expr.contains(';') {
        return false;
    }
    if expr.starts_with('@') {
        return true;
    }
    let end = expr
        .find(|c: char| !c.is_ascii_alphabetic() && c != '_')
        .unwrap_or(expr.len());
    let rest = &expr[end..];
    match &expr[..end] {
        "let" | "fn" | "unit" | "dimension" | "struct" | "use" => {
            rest.is_empty() || rest.starts_with(char::is_whitespace)
        }
        "print" | "assert" | "assert_eq" | "type" => rest.trim_start().starts_with('('),
        _ => false,
    }
}

fn is_unbound_single_last_result(expr: &str) -> bool {
    !expr.contains('\n') && !expr.contains(';') && contains_unquoted_ident(expr, &["ans", "_"])
}

/// Multi-statement definitions/imports or `ans`/`_` references use an isolated one-off context.
pub(super) fn requires_ephemeral_context(expr: &str) -> bool {
    if contains_unquoted_ident(expr, &["ans", "_"]) {
        return true;
    }
    (expr.contains('\n') || expr.contains(';'))
        && (expr.contains('@')
            || contains_unquoted_ident(expr, &["let", "fn", "unit", "dimension", "struct", "use"]))
}

pub(super) fn is_cacheable_expression(expr: &str) -> bool {
    !contains_unquoted_ident(expr, &["now", "today", "random", "tz", "local"])
}

fn contains_unquoted_ident(expr: &str, targets: &[&str]) -> bool {
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    let mut in_quotes = false;
    let mut prev_backslash = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if b == b'"' && !prev_backslash {
                in_quotes = false;
            }
            prev_backslash = b == b'\\' && !prev_backslash;
            i += 1;
            continue;
        }
        if b == b'"' {
            in_quotes = true;
            prev_backslash = false;
            i += 1;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let prev_non_ascii = start > 0 && !bytes[start - 1].is_ascii();
            let next_non_ascii = i < bytes.len() && !bytes[i].is_ascii();
            if !prev_non_ascii && !next_non_ascii && targets.contains(&&expr[start..i]) {
                return true;
            }
            continue;
        }
        i += 1;
    }
    false
}

fn is_plain_word(input: &str) -> bool {
    let mut chars = input.chars();
    chars
        .next()
        .is_some_and(|first| is_word_char(first) && chars.all(is_word_char))
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphabetic() || ch == '_' || ch == '\''
}
