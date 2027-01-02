//! Post-evaluation `NaN`/`Inf` rejection and IEEE-754 display-noise formatting.

/// Extracts the first rendered line, rejects non-finite results (`NaN`, `Inf`,
/// `∞`), and eliminates IEEE-754 ULP noise (e.g., `0.30000000000000004` -> `0.3`)
/// while preserving scientific notation and full precision for tiny/huge values.
pub(super) fn clean_rendered_output(rendered: &str) -> Option<String> {
    let line = rendered.lines().map(str::trim).find(|l| !l.is_empty())?;
    if contains_non_finite_token(line) {
        return None;
    }
    if let Some(approx_rest) = line.strip_prefix("≈ ") {
        let cleaned = clean_quantity_line(approx_rest.trim_start())?;
        return Some(format!("≈ {cleaned}"));
    }
    clean_quantity_line(line)
}

fn contains_non_finite_token(line: &str) -> bool {
    line.split_whitespace().any(|raw| {
        let trimmed = raw.trim_matches(['(', ')', ',', ';']);
        let unsigned = trimmed
            .strip_prefix('≈')
            .unwrap_or(trimmed)
            .trim_start_matches(['+', '-']);
        unsigned.eq_ignore_ascii_case("nan")
            || unsigned.eq_ignore_ascii_case("inf")
            || unsigned.eq_ignore_ascii_case("infinity")
            || unsigned == "∞"
    })
}

fn clean_quantity_line(line: &str) -> Option<String> {
    let split_at = line.find(char::is_whitespace).unwrap_or(line.len());
    let head = &line[..split_at];
    let tail = &line[split_at..];
    if !looks_like_decimal_float(head) {
        return Some(line.to_owned());
    }
    let cleaned_head = clean_decimal_token(head)?;
    Some(format!("{cleaned_head}{tail}"))
}

fn looks_like_decimal_float(token: &str) -> bool {
    let body = token.strip_prefix(['+', '-']).unwrap_or(token);
    if body.is_empty()
        || body.starts_with("0x")
        || body.starts_with("0X")
        || body.starts_with("0b")
        || body.starts_with("0B")
        || body.starts_with("0o")
        || body.starts_with("0O")
    {
        return false;
    }
    let (mantissa, exp_part) = match body.find(['e', 'E']) {
        Some(idx) => (&body[..idx], Some(&body[idx + 1..])),
        None => (body, None),
    };
    if mantissa.is_empty() {
        return false;
    }
    let mut saw_dot = false;
    let mut saw_digit = false;
    for byte in mantissa.bytes() {
        if byte.is_ascii_digit() {
            saw_digit = true;
        } else if byte == b'.' && !saw_dot {
            saw_dot = true;
        } else {
            return false;
        }
    }
    if !saw_digit {
        return false;
    }
    if let Some(exp) = exp_part {
        let exp_digits = exp.strip_prefix(['+', '-']).unwrap_or(exp);
        if exp_digits.is_empty() || !exp_digits.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
    }
    true
}

pub(super) fn clean_decimal_token(token: &str) -> Option<String> {
    let value: f64 = token.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    if value == 0.0 {
        return Some("0".to_owned());
    }
    let has_exp = token.contains('e') || token.contains('E');
    let has_frac_or_exp = token.contains('.') || has_exp;
    if !has_frac_or_exp {
        return Some(token.to_owned());
    }
    if !has_exp
        && let Some(int_part) = token.strip_suffix(".0")
        && !int_part.is_empty()
        && int_part != "-"
        && int_part != "+"
    {
        return Some(int_part.to_owned());
    }
    if significant_digit_count(token) < 13 {
        return Some(token.to_owned());
    }

    let abs_val = value.abs();
    let sci = format!("{abs_val:.12e}");
    let (mantissa, exp_str) = sci.split_once('e')?;
    let exp: i32 = exp_str.parse().ok()?;
    let mut digits: String = mantissa.chars().filter(|ch| *ch != '.').collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    if digits.len() > 11 {
        return Some(token.to_owned());
    }

    let neg = value.is_sign_negative();
    let candidate = if (-6..15).contains(&exp) {
        render_fixed_point(neg, &digits, exp)
    } else {
        render_scientific(neg, &digits, exp)
    };
    let parsed_cand: f64 = candidate.parse().ok()?;
    let tol = 1e-12 * abs_val.max(f64::MIN_POSITIVE);
    if (parsed_cand - value).abs() <= tol {
        Some(candidate)
    } else {
        Some(token.to_owned())
    }
}

fn significant_digit_count(token: &str) -> usize {
    let body = token.strip_prefix(['+', '-']).unwrap_or(token);
    let mantissa = body.split(['e', 'E']).next().unwrap_or(body);
    let mut seen_nonzero = false;
    let mut count = 0usize;
    for byte in mantissa.bytes() {
        if byte == b'.' {
            continue;
        }
        if byte != b'0' {
            seen_nonzero = true;
        }
        if seen_nonzero {
            count += 1;
        }
    }
    count
}

fn render_fixed_point(neg: bool, digits: &str, exp: i32) -> String {
    let sign = if neg { "-" } else { "" };
    let int_digits = exp + 1;
    if int_digits <= 0 {
        let leading_zeros = usize::try_from(-int_digits).unwrap_or(0);
        return format!("{sign}0.{}{digits}", "0".repeat(leading_zeros));
    }
    let split = usize::try_from(int_digits).unwrap_or(0);
    if split >= digits.len() {
        return format!("{sign}{digits}{}", "0".repeat(split - digits.len()));
    }
    format!("{sign}{}.{}", &digits[..split], &digits[split..])
}

fn render_scientific(neg: bool, digits: &str, exp: i32) -> String {
    let sign = if neg { "-" } else { "" };
    if digits.len() <= 1 {
        format!("{sign}{digits}e{exp}")
    } else {
        format!("{sign}{}.{}e{exp}", &digits[..1], &digits[1..])
    }
}
