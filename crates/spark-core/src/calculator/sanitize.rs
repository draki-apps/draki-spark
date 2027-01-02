//! Input normalization (CJK/fullwidth/typographic operators) and parser recursion bounds.

pub(super) const MAX_EXPR_BYTES: usize = 1024;
pub(super) const MAX_NESTING_DEPTH: usize = 64;
pub(super) const MAX_OPERATOR_COUNT: usize = 128;

/// Strips at most one leading `=`/`＝`, normalizes CJK & typographic math
/// characters, rejects plain words, and enforces expression size and bracket
/// nesting bounds before invoking Numbat's recursive-descent parser.
pub(super) fn prepare_expression(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('=')
        .or_else(|| trimmed.strip_prefix('＝'))
        .map_or(trimmed, str::trim);
    if stripped.is_empty()
        || stripped.len() > MAX_EXPR_BYTES
        || stripped.starts_with('=')
        || stripped.starts_with('＝')
    {
        return None;
    }
    let normalized = normalize_math_chars(stripped);
    let normalized_trimmed = normalized.trim();
    if normalized_trimmed.is_empty()
        || normalized_trimmed.starts_with('=')
        || is_plain_word(normalized_trimmed)
        || !passes_structural_bounds(normalized_trimmed)
    {
        return None;
    }
    Some((stripped.to_owned(), normalized_trimmed.to_owned()))
}

pub(super) fn normalize_math_chars(input: &str) -> String {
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
    out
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
    let mut stack = Vec::with_capacity(16);
    let mut operator_count = 0usize;
    let mut in_quotes = false;
    let mut prev_backslash = false;

    for ch in expr.chars() {
        if in_quotes {
            if ch == '"' && !prev_backslash {
                in_quotes = false;
            }
            prev_backslash = ch == '\\' && !prev_backslash;
            continue;
        }
        if ch == '"' {
            in_quotes = true;
            prev_backslash = false;
            continue;
        }
        match ch {
            '(' => {
                if stack.len() >= MAX_NESTING_DEPTH {
                    return false;
                }
                stack.push(')');
            }
            '[' => {
                if stack.len() >= MAX_NESTING_DEPTH {
                    return false;
                }
                stack.push(']');
            }
            '{' => {
                if stack.len() >= MAX_NESTING_DEPTH {
                    return false;
                }
                stack.push('}');
            }
            ')' | ']' | '}' => {
                if stack.pop() != Some(ch) {
                    return false;
                }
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
    !in_quotes && stack.is_empty()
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
