use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use draki_plugin_i18n::{FormatValue, I18nEngine, MissingKeyPolicy, extract_placeholders};
use serde_json::Value;

use super::*;

fn locales_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("locales")
}

fn flatten_catalog_tree(
    locale: &str,
    value: &Value,
    prefix: &str,
    out: &mut BTreeMap<String, String>,
) {
    let obj = value
        .as_object()
        .unwrap_or_else(|| panic!("locale `{locale}` at `{prefix}` must be a JSON object"));
    for (segment, child) in obj {
        assert!(
            !segment.trim().is_empty() && segment == segment.trim() && !segment.contains(".."),
            "invalid key segment `{segment}` in locale `{locale}`"
        );
        let full_key = if prefix.is_empty() {
            segment.clone()
        } else {
            format!("{prefix}.{segment}")
        };
        match child {
            Value::String(text) => {
                assert!(
                    !text.trim().is_empty(),
                    "translation value for `{full_key}` in `{locale}` must not be empty"
                );
                let prev = out.insert(full_key.clone(), text.clone());
                assert!(
                    prev.is_none(),
                    "duplicate flattened key `{full_key}` in locale `{locale}`"
                );
            }
            Value::Object(_) => flatten_catalog_tree(locale, child, &full_key, out),
            other => panic!(
                "unsupported JSON value `{other}` at `{full_key}` in `{locale}` (expected string or object)"
            ),
        }
    }
}

fn load_disk_locale_maps() -> BTreeMap<String, BTreeMap<String, String>> {
    let dir = locales_dir();
    assert!(
        dir.is_dir(),
        "external locales/ directory must exist at {}",
        dir.display()
    );
    let mut catalogs = BTreeMap::new();
    for entry in std::fs::read_dir(&dir).expect("read locales dir") {
        let entry = entry.expect("locale dir entry");
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let locale = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .expect("valid locale file stem")
            .to_string();
        let raw = std::fs::read_to_string(&path).expect("read locale json");
        let parsed: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|err| panic!("invalid JSON in {}: {err}", path.display()));
        let mut flat = BTreeMap::new();
        flatten_catalog_tree(&locale, &parsed, "", &mut flat);
        catalogs.insert(locale, flat);
    }
    catalogs
}

#[test]
fn locale_files_on_disk_match_bundled_catalogs_and_have_100_percent_key_parity() {
    let disk = load_disk_locale_maps();
    assert!(
        disk.contains_key("en") && disk.contains_key("zh-CN"),
        "expected both `en.json` and `zh-CN.json` in locales/, found {:?}",
        disk.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        disk.len(),
        BUNDLED_CATALOGS.len(),
        "every locales/*.json file on disk must be registered in BUNDLED_CATALOGS"
    );
    for &(locale, bundled_raw) in BUNDLED_CATALOGS {
        let on_disk_raw =
            std::fs::read_to_string(locales_dir().join(format!("{locale}.json"))).unwrap();
        assert_eq!(
            bundled_raw, on_disk_raw,
            "bundled `{locale}` catalog diverged from disk"
        );
    }

    let base_keys: BTreeSet<String> = disk["en"].keys().cloned().collect();
    assert!(
        base_keys.len() >= 180,
        "expected comprehensive catalog (>= 180 keys), found {}",
        base_keys.len()
    );

    for (locale, map) in &disk {
        let locale_keys: BTreeSet<String> = map.keys().cloned().collect();
        let missing: Vec<&String> = base_keys.difference(&locale_keys).collect();
        let extra: Vec<&String> = locale_keys.difference(&base_keys).collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "key parity mismatch for locale `{locale}`: missing={missing:?}, extra={extra:?}"
        );
    }
}

#[test]
fn locale_files_have_matching_icu_interpolation_placeholders_across_all_locales() {
    let disk = load_disk_locale_maps();
    let en_map = &disk["en"];

    for (key, en_template) in en_map {
        let en_vars = extract_placeholders(en_template).unwrap_or_else(|err| {
            panic!("invalid ICU template in `en` for `{key}` (`{en_template}`): {err}")
        });
        for (locale, map) in &disk {
            if locale == "en" {
                continue;
            }
            let target_template = &map[key];
            let target_vars = extract_placeholders(target_template).unwrap_or_else(|err| {
                panic!(
                    "invalid ICU template in `{locale}` for `{key}` (`{target_template}`): {err}"
                )
            });
            assert_eq!(
                en_vars, target_vars,
                "placeholder mismatch for key `{key}`: en={en_vars:?} vs {locale}={target_vars:?}"
            );
        }
    }

    assert_eq!(
        extract_placeholders(&en_map["shell.resultsCount"]).unwrap(),
        BTreeSet::from(["count".to_string()])
    );
    assert_eq!(
        extract_placeholders(&en_map["preview.pageOf"]).unwrap(),
        BTreeSet::from(["page".to_string(), "total".to_string()])
    );
    assert_eq!(
        extract_placeholders(&en_map["permissions.guidanceTitle"]).unwrap(),
        BTreeSet::from(["permission".to_string(), "plugin".to_string()])
    );
    assert_eq!(
        extract_placeholders(&en_map["errors.autostartUpdate"]).unwrap(),
        BTreeSet::from(["detail".to_string()])
    );
    assert!(
        extract_placeholders(&en_map["help.summaries.quicklinks"])
            .unwrap()
            .is_empty()
    );
    assert!(
        extract_placeholders(&en_map["settings.snippets.bodyPlaceholder"])
            .unwrap()
            .is_empty()
    );
}

#[test]
fn runtime_lookup_switching_interpolation_and_fallback_work_end_to_end() {
    let i18n = new_engine().expect("build engine");
    assert_eq!(i18n.default_locale().as_str(), "en");
    assert_eq!(i18n.current_locale().as_str(), "en");

    assert_eq!(i18n.t("settings.general.appearanceTitle"), "Appearance");
    assert_eq!(i18n.t("shell.footer.actions"), "Actions");
    assert_eq!(
        i18n.format("shell.resultsCount", &[("count", FormatValue::from(12))])
            .unwrap(),
        "12 results"
    );
    assert_eq!(
        i18n.format(
            "preview.pageOf",
            &[
                ("page", FormatValue::from(3)),
                ("total", FormatValue::from(10)),
            ]
        )
        .unwrap(),
        "Page 3 / 10"
    );
    assert!(
        i18n.t("help.summaries.quicklinks")
            .contains("{query} substitution")
    );

    i18n.set_locale("zh-CN").expect("switch to zh-CN");
    assert_eq!(i18n.current_locale().as_str(), "zh-CN");
    assert_eq!(i18n.t("settings.general.appearanceTitle"), "外观");
    assert_eq!(i18n.t("shell.footer.actions"), "操作");
    assert_eq!(
        i18n.format("shell.resultsCount", &[("count", FormatValue::from(12))])
            .unwrap(),
        "12 个结果"
    );
    assert_eq!(
        i18n.format(
            "errors.autostartUpdate",
            &[("detail", FormatValue::from("permission denied"))]
        )
        .unwrap(),
        "无法更新开机自启: permission denied"
    );
    assert!(
        i18n.t("help.summaries.quicklinks")
            .contains("{query} 占位符")
    );

    assert_eq!(
        i18n.format_for("fr-FR", "settings.general.appearanceTitle", &[])
            .unwrap(),
        "Appearance"
    );

    i18n.load_catalog_json("ja", r#"{"shell":{"footer":{"actions":"アクション"}}}"#)
        .expect("load partial ja catalog");
    i18n.set_locale("ja-JP").expect("switch to ja-JP");
    assert_eq!(i18n.t("shell.footer.actions"), "アクション");
    assert_eq!(i18n.t("settings.general.appearanceTitle"), "Appearance");

    assert_eq!(i18n.t("missing.nonexistent.key"), "missing.nonexistent.key");
    i18n.set_missing_key_policy(MissingKeyPolicy::CustomPlaceholder("[!{key}!]".to_string()));
    assert_eq!(
        i18n.t("missing.nonexistent.key"),
        "[!missing.nonexistent.key!]"
    );

    let disk_engine = I18nEngine::new("en").unwrap();
    disk_engine.set_allowed_roots(vec![locales_dir()]);
    let en_count = disk_engine
        .load_catalog_file("en", locales_dir().join("en.json"))
        .expect("load locales/en.json from disk");
    let zh_count = disk_engine
        .load_catalog_file("zh-CN", locales_dir().join("zh-CN.json"))
        .expect("load locales/zh-CN.json from disk");
    assert_eq!(en_count, zh_count);
    assert_eq!(t_for("zh_CN", "help.indexTitle"), "帮助文档");
    assert_eq!(t_for("en-US", "help.indexTitle"), "Help & Guides");
}

#[test]
fn hardened_bcp47_fallback_lists_malformed_templates_and_bad_keys_never_panic() {
    // Fast-path standard tags borrow static slices with zero allocation.
    assert!(matches!(resolve_bcp47_locale("en"), Cow::Borrowed("en")));
    assert!(matches!(
        resolve_bcp47_locale("zh-CN"),
        Cow::Borrowed("zh-CN")
    ));
    assert!(matches!(
        resolve_bcp47_locale("zh_CN"),
        Cow::Borrowed("zh-CN")
    ));
    assert!(matches!(resolve_bcp47_locale("POSIX"), Cow::Borrowed("en")));
    assert!(matches!(
        resolve_bcp47_locale("C.UTF-8"),
        Cow::Borrowed("en")
    ));

    // GNU LANGUAGE colon lists, Accept-Language headers, Mandarin ISO 639-3, and corrupt tags.
    assert_eq!(t_for("fr_CA:zh_CN.UTF-8:en", "help.indexTitle"), "帮助文档");
    assert_eq!(
        t_for("de-DE, zh-Hans;q=0.9, en;q=0.8", "help.indexTitle"),
        "帮助文档"
    );
    assert_eq!(t_for("C:cmn-Hans-CN", "help.indexTitle"), "帮助文档");
    assert_eq!(t_for("!!!invalid!!!", "help.indexTitle"), "Help & Guides");
    assert_eq!(t_for(&"x".repeat(4096), "help.indexTitle"), "Help & Guides");

    // Parameterized key with zero args preserves requested `zh-CN` locale instead of active `en`.
    assert_eq!(t_for("zh-CN", "shell.resultsCount"), "{count} 个结果");

    // Empty, whitespace-only, control-char, and padded keys handle gracefully.
    assert_eq!(t(""), "");
    assert_eq!(t("   \t "), "");
    assert_eq!(t("bad\x07key"), "");
    assert_eq!(t_for("zh-CN", "  shell.footer.actions  "), "操作");

    // Malformed runtime override in zh-CN falls back cleanly to valid `en` catalog entry.
    let custom = new_engine().expect("engine");
    custom
        .set_override("zh-CN", "shell.resultsCount", "损坏模板 {unclosed")
        .expect("override zh-CN");
    assert_eq!(
        format_in_engine(
            &custom,
            Some("zh-CN"),
            "shell.resultsCount",
            &[("count", FormatValue::from(7))]
        ),
        "7 results"
    );

    // When `en` itself has a malformed template, tolerant single-pass interpolation substitutes
    // valid `{count}` placeholders, unescapes `{{`/`}}`, and preserves unclosed braces safely.
    custom
        .set_override(
            "en",
            "custom.malformed",
            "Broken {unclosed: {count} items {{ok}} and {missing}",
        )
        .expect("override en");
    assert_eq!(
        format_in_engine(
            &custom,
            Some("en"),
            "custom.malformed",
            &[("count", FormatValue::from(42))]
        ),
        "Broken {unclosed: 42 items {ok} and {missing}"
    );
}
