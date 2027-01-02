//! External locale catalog loader and runtime translation helpers backed by `draki-plugin-i18n`.

use std::borrow::Cow;
use std::sync::OnceLock;

pub use draki_plugin_i18n::{FormatValue, I18nEngine, I18nError, I18nPlugin};

pub const DEFAULT_LOCALE: &str = "en";
pub const ZH_CN_LOCALE: &str = "zh-CN";
pub const EN_LOCALE_JSON: &str = include_str!("../../../../locales/en.json");
pub const ZH_CN_LOCALE_JSON: &str = include_str!("../../../../locales/zh-CN.json");

pub const BUNDLED_CATALOGS: &[(&str, &str)] = &[
    (DEFAULT_LOCALE, EN_LOCALE_JSON),
    (ZH_CN_LOCALE, ZH_CN_LOCALE_JSON),
];

const MAX_LOCALE_RAW_BYTES: usize = 256;

/// Builds a fresh [`I18nEngine`] preloaded with all external JSON locale catalogs under `locales/`.
pub fn new_engine() -> Result<I18nEngine, I18nError> {
    let engine = I18nEngine::new(DEFAULT_LOCALE)?;
    for &(locale, raw_json) in BUNDLED_CATALOGS {
        engine.load_catalog_json(locale, raw_json)?;
    }
    Ok(engine)
}

/// Returns the shared process-wide [`I18nEngine`] backed by `locales/*.json`.
pub fn engine() -> &'static I18nEngine {
    static ENGINE: OnceLock<I18nEngine> = OnceLock::new();
    ENGINE.get_or_init(|| match new_engine() {
        Ok(eng) => eng,
        Err(_) => build_resilient_fallback_engine(),
    })
}

fn build_resilient_fallback_engine() -> I18nEngine {
    let Ok(eng) = I18nEngine::new(DEFAULT_LOCALE) else {
        unreachable!("compile-time DEFAULT_LOCALE `en` is a valid BCP-47 tag")
    };
    for &(locale, raw_json) in BUNDLED_CATALOGS {
        let _ = eng.load_catalog_json(locale, raw_json);
    }
    eng
}

/// Creates a Draki [`I18nPlugin`] sharing the preloaded Spark [`I18nEngine`].
pub fn plugin() -> I18nPlugin {
    I18nPlugin::with_engine(engine().clone())
}

/// Synchronizes the active [`I18nEngine`] locale with a Spark locale preference or BCP-47 tag.
pub fn set_locale(locale: &str) {
    let resolved = resolve_locale_for_engine(engine(), locale);
    let _ = engine().set_locale(&resolved);
}

/// Translates `key` in the active process locale (falling back to `en`).
pub fn t(key: &str) -> String {
    format_in_engine(engine(), None, key, &[])
}

/// Translates `key` for an explicit `locale` tag (falling back to `en`).
pub fn t_for(locale: &str, key: &str) -> String {
    format_in_engine(engine(), Some(locale), key, &[])
}

/// Formats `key` with ICU named parameters in the active process locale.
pub fn format(key: &str, args: &[(&str, FormatValue)]) -> String {
    format_in_engine(engine(), None, key, args)
}

/// Formats `key` with ICU named parameters for an explicit `locale` tag (falling back to `en`).
pub fn format_for(locale: &str, key: &str, args: &[(&str, FormatValue)]) -> String {
    format_in_engine(engine(), Some(locale), key, args)
}

/// Resilient translation/interpolation against an explicit [`I18nEngine`] instance.
///
/// Handles malformed runtime ICU templates (falling back to `en` or panic-free best-effort
/// variable substitution), missing keys, whitespace/control-char keys, and BCP-47 fallback lists.
pub fn format_in_engine(
    eng: &I18nEngine,
    locale: Option<&str>,
    key: &str,
    args: &[(&str, FormatValue)],
) -> String {
    let clean_key = key.trim();
    if clean_key.is_empty() || clean_key.chars().any(char::is_control) {
        return String::new();
    }

    let resolved_locale = locale.map(|raw| resolve_locale_for_engine(eng, raw));
    let primary = match resolved_locale.as_deref() {
        Some(target) => eng.format_for(target, clean_key, args),
        None => eng.format(clean_key, args),
    };

    match primary {
        Ok(rendered) => rendered,
        Err(I18nError::MessageSyntax { template, .. }) => {
            let active_is_default = match resolved_locale.as_deref() {
                Some(target) => target.eq_ignore_ascii_case(DEFAULT_LOCALE),
                None => eng
                    .current_locale()
                    .as_str()
                    .eq_ignore_ascii_case(DEFAULT_LOCALE),
            };
            if !active_is_default
                && eng.has_key_for(DEFAULT_LOCALE, clean_key).unwrap_or(false)
                && let Ok(fallback) = eng.format_for(DEFAULT_LOCALE, clean_key, args)
            {
                return fallback;
            }
            interpolate_tolerant(&template, args)
        }
        Err(_) => eng
            .format_for(DEFAULT_LOCALE, clean_key, args)
            .unwrap_or_else(|_| clean_key.to_string()),
    }
}

/// Resolves a raw preference, POSIX `LANG`/`LANGUAGE` list, or HTTP `Accept-Language` string
/// into a valid BCP-47 tag with zero allocations for standard `"en"` / `"zh-CN"` tags.
pub fn resolve_bcp47_locale(raw: &str) -> Cow<'static, str> {
    resolve_locale_for_engine(engine(), raw)
}

fn resolve_locale_for_engine(eng: &I18nEngine, raw: &str) -> Cow<'static, str> {
    let trimmed = raw.trim();
    if let Some(fast) = fast_known_locale(trimmed) {
        return Cow::Borrowed(fast);
    }
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("system")
        || trimmed.eq_ignore_ascii_case("auto")
        || trimmed.eq_ignore_ascii_case("default")
    {
        return Cow::Borrowed(crate::preferences::detect_system_locale());
    }
    let bounded = truncate_utf8_boundary(trimmed, MAX_LOCALE_RAW_BYTES);
    let has_multiple = bounded.contains(':') || bounded.contains(',');

    let mut first_valid: Option<Cow<'static, str>> = None;
    for raw_item in bounded.split([':', ',']) {
        let Some(candidate) = sanitize_single_bcp47_candidate(raw_item) else {
            continue;
        };
        if !has_multiple {
            return candidate;
        }
        if engine_supports_language(eng, &candidate) {
            return candidate;
        }
        if first_valid.is_none() {
            first_valid = Some(candidate);
        }
    }
    first_valid.unwrap_or(Cow::Borrowed(DEFAULT_LOCALE))
}

#[inline]
fn fast_known_locale(trimmed: &str) -> Option<&'static str> {
    if trimmed.eq_ignore_ascii_case("en") {
        Some(DEFAULT_LOCALE)
    } else if trimmed.eq_ignore_ascii_case("zh-CN")
        || trimmed.eq_ignore_ascii_case("zh_CN")
        || trimmed.eq_ignore_ascii_case("zh")
        || trimmed.eq_ignore_ascii_case("zh-Hans")
        || trimmed.eq_ignore_ascii_case("zh_Hans")
    {
        Some(ZH_CN_LOCALE)
    } else if trimmed.eq_ignore_ascii_case("c")
        || trimmed.eq_ignore_ascii_case("c.utf-8")
        || trimmed.eq_ignore_ascii_case("c.utf8")
        || trimmed.eq_ignore_ascii_case("posix")
    {
        Some(DEFAULT_LOCALE)
    } else {
        None
    }
}

fn sanitize_single_bcp47_candidate(raw_item: &str) -> Option<Cow<'static, str>> {
    let before_weight = raw_item.split(';').next().unwrap_or("").trim();
    let unquoted = before_weight
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .trim();
    if unquoted.is_empty() || unquoted.chars().any(char::is_control) {
        return None;
    }
    if let Some(fast) = fast_known_locale(unquoted) {
        if unquoted.eq_ignore_ascii_case("c")
            || unquoted.to_ascii_lowercase().starts_with("c.")
            || unquoted.eq_ignore_ascii_case("posix")
        {
            return None;
        }
        return Some(Cow::Borrowed(fast));
    }
    let head = unquoted.split(['.', '@']).next().unwrap_or("").trim();
    if head.is_empty() || head.eq_ignore_ascii_case("c") || head.eq_ignore_ascii_case("posix") {
        return None;
    }
    let normalized = head.replace('_', "-");
    let lower = normalized.to_ascii_lowercase();
    if lower == "zh" || lower.starts_with("zh-") || lower == "cmn" || lower.starts_with("cmn-") {
        return Some(Cow::Borrowed(ZH_CN_LOCALE));
    }
    if draki_plugin_i18n::Locale::parse(&normalized).is_ok() {
        Some(Cow::Owned(normalized))
    } else {
        None
    }
}

fn engine_supports_language(eng: &I18nEngine, candidate: &str) -> bool {
    let primary = candidate.split('-').next().unwrap_or(candidate);
    eng.available_locales().iter().any(|loc| {
        let loaded_primary = loc.as_str().split('-').next().unwrap_or(loc.as_str());
        loaded_primary.eq_ignore_ascii_case(primary)
    })
}

fn truncate_utf8_boundary(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Panic-free best-effort interpolator used only when a custom/override template fails strict ICU parsing.
pub(crate) fn interpolate_tolerant(template: &str, args: &[(&str, FormatValue)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch == '{' {
            if chars.peek().is_some_and(|&(_, next)| next == '{') {
                let _ = chars.next();
                out.push('{');
                continue;
            }
            let tail = &template[idx + 1..];
            if let Some(close_offset) = tail.find('}') {
                let inner = &tail[..close_offset];
                let trimmed_var = inner.trim();
                if is_simple_identifier(trimmed_var) {
                    if let Some((_, val)) = args.iter().rev().find(|(k, _)| *k == trimmed_var) {
                        out.push_str(&val.to_string());
                    } else {
                        out.push('{');
                        out.push_str(trimmed_var);
                        out.push('}');
                    }
                    let target_byte = idx + 1 + close_offset + 1;
                    while chars.peek().is_some_and(|&(pos, _)| pos < target_byte) {
                        let _ = chars.next();
                    }
                    continue;
                }
            }
            out.push('{');
        } else if ch == '}' {
            if chars.peek().is_some_and(|&(_, next)| next == '}') {
                let _ = chars.next();
            }
            out.push('}');
        } else {
            out.push(ch);
        }
    }
    out
}

fn is_simple_identifier(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

#[cfg(test)]
mod tests;
