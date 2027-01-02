//! Zero-allocation recursive-descent fast path for pure scalar arithmetic.
//!
//! Matches Numbat's exact operator precedence (`+`/`-` < `*`/`/` < unary `+`/`-` < `^`/`**` right-assoc)
//! and number formatting for dimensionless scalar expressions, falling back to Numbat whenever
//! units, identifiers, functions, percentages, factorials, or extreme scientific exponents appear.

use super::format::clean_decimal_token;

const MAX_EXACT_F64_INT: f64 = 9_007_199_254_740_992.0;

pub(super) enum ScalarOutcome {
    Value(String),
    NonFinite,
    Fallback,
}

pub(super) fn try_eval_scalar(expr: &str) -> ScalarOutcome {
    if !can_attempt_scalar(expr) {
        return ScalarOutcome::Fallback;
    }
    let mut parser = ScalarParser {
        bytes: expr.as_bytes(),
        pos: 0,
    };
    let res = match parser.parse_term() {
        Ok(val) => val,
        Err(ParseAbort::NonFinite) => return ScalarOutcome::NonFinite,
        Err(ParseAbort::Fallback) => return ScalarOutcome::Fallback,
    };
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return ScalarOutcome::Fallback;
    }
    format_scalar_value(res)
}

fn can_attempt_scalar(expr: &str) -> bool {
    expr.is_ascii()
        && expr.bytes().all(|b| {
            b.is_ascii_hexdigit()
                || matches!(
                    b,
                    b' ' | b'\t'
                        | b'+'
                        | b'-'
                        | b'*'
                        | b'/'
                        | b'^'
                        | b'('
                        | b')'
                        | b'.'
                        | b'_'
                        | b'x'
                        | b'X'
                        | b'o'
                        | b'O'
                )
        })
}

enum ParseAbort {
    NonFinite,
    Fallback,
}

struct ScalarParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> ScalarParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t') {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<u8> {
        self.bytes.get(self.pos + 1).copied()
    }

    fn parse_term(&mut self) -> Result<f64, ParseAbort> {
        let mut lhs = self.parse_factor()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'+') => {
                    self.pos += 1;
                    lhs += self.parse_factor()?;
                }
                Some(b'-') => {
                    self.pos += 1;
                    lhs -= self.parse_factor()?;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_factor(&mut self) -> Result<f64, ParseAbort> {
        let mut lhs = self.parse_unary()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(b'*') if self.peek2() != Some(b'*') => {
                    self.pos += 1;
                    lhs *= self.parse_unary()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let rhs = self.parse_unary()?;
                    if rhs == 0.0 {
                        return Err(ParseAbort::NonFinite);
                    }
                    lhs /= rhs;
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<f64, ParseAbort> {
        self.skip_ws();
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<f64, ParseAbort> {
        let lhs = self.parse_primary()?;
        self.skip_ws();
        let has_power = if self.peek() == Some(b'^') {
            self.pos += 1;
            true
        } else if self.peek() == Some(b'*') && self.peek2() == Some(b'*') {
            self.pos += 2;
            true
        } else {
            false
        };
        if !has_power {
            return Ok(lhs);
        }
        self.skip_ws();
        let neg_exp = match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                self.skip_ws();
                if matches!(self.peek(), Some(b'-' | b'+')) {
                    return Err(ParseAbort::Fallback);
                }
                true
            }
            Some(b'+') => return Err(ParseAbort::Fallback),
            _ => false,
        };
        let mut rhs = self.parse_power()?;
        if neg_exp {
            rhs = -rhs;
        }
        if (lhs == 0.0 && rhs < 0.0) || (lhs < 0.0 && rhs.trunc() != rhs) {
            return Err(ParseAbort::NonFinite);
        }
        let out = lhs.powf(rhs);
        out.is_finite().then_some(out).ok_or(ParseAbort::NonFinite)
    }

    fn parse_primary(&mut self) -> Result<f64, ParseAbort> {
        self.skip_ws();
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let inner = self.parse_term()?;
                self.skip_ws();
                if self.peek() != Some(b')') {
                    return Err(ParseAbort::Fallback);
                }
                self.pos += 1;
                Ok(inner)
            }
            Some(b'0') if matches!(self.peek2(), Some(b'x' | b'o' | b'b')) => {
                self.parse_base_integer()
            }
            Some(b'0'..=b'9' | b'.') => self.parse_decimal(),
            _ => Err(ParseAbort::Fallback),
        }
    }

    fn parse_base_integer(&mut self) -> Result<f64, ParseAbort> {
        let radix: u32 = match self.bytes[self.pos + 1] {
            b'x' => 16,
            b'o' => 8,
            _ => 2,
        };
        self.pos += 2;
        let is_digit = |b: u8| match radix {
            16 => b.is_ascii_hexdigit(),
            8 => (b'0'..=b'7').contains(&b),
            _ => b == b'0' || b == b'1',
        };
        if !self.peek().is_some_and(is_digit) {
            return Err(ParseAbort::Fallback);
        }
        let mut acc: i128 = 0;
        let mut last_underscore = false;
        while let Some(b) = self.peek() {
            if b == b'_' {
                last_underscore = true;
                self.pos += 1;
                continue;
            }
            if !is_digit(b) {
                break;
            }
            last_underscore = false;
            let digit = (b as char).to_digit(radix).ok_or(ParseAbort::Fallback)?;
            acc = acc
                .checked_mul(i128::from(radix))
                .and_then(|v| v.checked_add(i128::from(digit)))
                .ok_or(ParseAbort::Fallback)?;
            self.pos += 1;
        }
        if last_underscore
            || self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
        {
            return Err(ParseAbort::Fallback);
        }
        Ok(acc as f64)
    }

    fn parse_decimal(&mut self) -> Result<f64, ParseAbort> {
        let start = self.pos;
        let mut has_underscore = false;
        let leading_dot = self.peek() == Some(b'.');

        if !leading_dot {
            self.consume_digits(&mut has_underscore)?;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if (leading_dot && !self.peek().is_some_and(|b| b.is_ascii_digit()))
                || self.peek() == Some(b'_')
            {
                return Err(ParseAbort::Fallback);
            }
            if self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.consume_digits(&mut has_underscore)?;
            }
            if self.peek() == Some(b'.') {
                return Err(ParseAbort::Fallback);
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            if !self
                .peek2()
                .is_some_and(|b| b.is_ascii_digit() || b == b'+' || b == b'-')
            {
                return Err(ParseAbort::Fallback);
            }
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return Err(ParseAbort::Fallback);
            }
            self.consume_digits(&mut has_underscore)?;
            if self.peek() == Some(b'.') {
                return Err(ParseAbort::Fallback);
            }
        }
        if self
            .peek()
            .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        {
            return Err(ParseAbort::Fallback);
        }

        let raw =
            std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ParseAbort::Fallback)?;
        let val = parse_float_token(raw, has_underscore)?;
        val.is_finite().then_some(val).ok_or(ParseAbort::NonFinite)
    }

    fn consume_digits(&mut self, has_underscore: &mut bool) -> Result<(), ParseAbort> {
        let mut last = None;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                last = Some(b);
                self.pos += 1;
            } else if b == b'_' {
                *has_underscore = true;
                last = Some(b);
                self.pos += 1;
            } else {
                break;
            }
        }
        if last == Some(b'_') {
            return Err(ParseAbort::Fallback);
        }
        Ok(())
    }
}

fn parse_float_token(raw: &str, has_underscore: bool) -> Result<f64, ParseAbort> {
    if !has_underscore {
        return raw.parse().map_err(|_| ParseAbort::Fallback);
    }
    let mut stack_buf = [0u8; 64];
    let mut len = 0usize;
    for &b in raw.as_bytes() {
        if b == b'_' {
            continue;
        }
        if len >= stack_buf.len() {
            return Err(ParseAbort::Fallback);
        }
        stack_buf[len] = b;
        len += 1;
    }
    std::str::from_utf8(&stack_buf[..len])
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or(ParseAbort::Fallback)
}

fn format_scalar_value(val: f64) -> ScalarOutcome {
    if !val.is_finite() {
        return ScalarOutcome::NonFinite;
    }
    if val == 0.0 {
        return ScalarOutcome::Value("0".to_owned());
    }
    if val.trunc() == val && val.abs() < MAX_EXACT_F64_INT {
        return ScalarOutcome::Value((val as i64).to_string());
    }
    let abs_val = val.abs();
    if !(1e-5..1e6).contains(&abs_val) {
        return ScalarOutcome::Fallback;
    }
    let sci = format!("{abs_val:.11e}");
    let Some((mantissa, exp_str)) = sci.split_once('e') else {
        return ScalarOutcome::Fallback;
    };
    let Ok(exp) = exp_str.parse::<i32>() else {
        return ScalarOutcome::Fallback;
    };
    let mut digits: String = mantissa.chars().filter(|&ch| ch != '.').collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    let sign = if val.is_sign_negative() { "-" } else { "" };
    let int_digits = exp + 1;
    let fixed = if int_digits <= 0 {
        let zeros = usize::try_from(-int_digits).unwrap_or(0);
        format!("{sign}0.{}{digits}", "0".repeat(zeros))
    } else {
        let split = usize::try_from(int_digits).unwrap_or(0);
        if split >= digits.len() {
            format!("{sign}{digits}{}", "0".repeat(split - digits.len()))
        } else {
            format!("{sign}{}.{}", &digits[..split], &digits[split..])
        }
    };
    ScalarOutcome::Value(clean_decimal_token(&fixed).unwrap_or(fixed))
}
