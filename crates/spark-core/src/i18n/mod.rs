//! External locale catalog loader and runtime translation helpers backed by `draki-plugin-i18n`.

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
    ENGINE.get_or_init(|| new_engine().expect("bundled locales/*.json catalogs must be valid"))
}

/// Creates a Draki [`I18nPlugin`] sharing the preloaded Spark [`I18nEngine`].
pub fn plugin() -> I18nPlugin {
    I18nPlugin::with_engine(engine().clone())
}

/// Synchronizes the active [`I18nEngine`] locale with a Spark locale preference or BCP-47 tag.
pub fn set_locale(locale: &str) {
    let resolved = resolve_locale_tag(locale);
    let _ = engine().set_locale(&resolved);
}

/// Translates `key` in the active process locale (falling back to `en`).
pub fn t(key: &str) -> String {
    engine().t(key)
}

/// Translates `key` for an explicit `locale` tag (falling back to `en`).
pub fn t_for(locale: &str, key: &str) -> String {
    let target = resolve_locale_tag(locale);
    engine()
        .format_for(&target, key, &[])
        .unwrap_or_else(|_| engine().t(key))
}

/// Formats `key` with ICU named parameters in the active process locale.
pub fn format(key: &str, args: &[(&str, FormatValue)]) -> String {
    engine()
        .format(key, args)
        .unwrap_or_else(|_| engine().t(key))
}

/// Formats `key` with ICU named parameters for an explicit `locale` tag (falling back to `en`).
pub fn format_for(locale: &str, key: &str, args: &[(&str, FormatValue)]) -> String {
    let target = resolve_locale_tag(locale);
    engine()
        .format_for(&target, key, args)
        .unwrap_or_else(|_| format(key, args))
}

fn resolve_locale_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return crate::preferences::detect_system_locale().to_string();
    }
    let head = trimmed
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .replace('_', "-");
    if head.eq_ignore_ascii_case("zh") || head.to_ascii_lowercase().starts_with("zh-") {
        ZH_CN_LOCALE.to_string()
    } else if draki_plugin_i18n::Locale::parse(&head).is_ok() {
        head
    } else {
        DEFAULT_LOCALE.to_string()
    }
}

#[cfg(test)]
mod tests;
