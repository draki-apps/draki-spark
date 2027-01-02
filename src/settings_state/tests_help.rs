use super::super::*;
use super::*;

struct ResetHelpNavGuard;

impl Drop for ResetHelpNavGuard {
    fn drop(&mut self) {
        crate::runtime_bridge::save_help_titles("Help & Guides", "帮助文档");
        crate::runtime_bridge::save_settings_tab("general");
        crate::runtime_bridge::set_return_to_help_index(false);
    }
}

#[test]
fn help_navigation_and_escape_state_transitions() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _reset = ResetHelpNavGuard;

    let mut state = State::default();
    assert!(state.help_topic.is_empty());
    assert!(!state.help_found);

    // Empty topic opens the Help directory index.
    state.open_help("  ".to_string());
    assert_eq!(state.help_topic, "index");
    assert!(state.help_found);
    assert_eq!(state.help_title_en, "Help & Guides");
    assert_eq!(state.help_title_zh, "帮助文档");

    // Known topic (case-insensitive) populates metadata and unified `/settings/help` titles.
    state.open_help("MARKS".to_string());
    assert_eq!(state.help_topic, "marks");
    assert!(state.help_found);
    assert_eq!(state.help_title_en, "Global Single-Letter Marks");
    assert_eq!(state.help_trigger, "mk / '");
    assert_eq!(
        crate::runtime_bridge::current_help_titles(),
        (
            "Global Single-Letter Marks".to_string(),
            "全局单字母标记".to_string()
        )
    );
    assert_eq!(
        help::help_route_for("marks"),
        Some("/settings/help?marks=1".to_string())
    );
    assert_eq!(help::help_route_for("unknown-topic"), None);

    // Direct transition from known topic -> unknown topic clears stale trigger and sets fallback titles.
    state.open_help("custom-third-party".to_string());
    assert_eq!(state.help_topic, "custom-third-party");
    assert!(!state.help_found);
    assert_eq!(state.help_title_en, "custom-third-party");
    assert_eq!(state.help_title_zh, "custom-third-party");
    assert!(state.help_trigger.is_empty());

    // Escape closes Help back to Settings instead of closing Settings.
    state.handle_escape();
    assert!(state.help_topic.is_empty());
    assert!(!state.help_found);

    // Selecting a Settings tab also closes an open Help view.
    state.open_help("sync".to_string());
    assert!(state.help_found);
    state.select_tab("plugins".to_string());
    assert_eq!(state.active_tab, "plugins");
    assert!(state.help_topic.is_empty());
    assert!(!state.help_found);
}

#[test]
fn every_core_and_bundled_plugin_maps_to_unified_help_route_and_mdx_file() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let docs_dir = manifest_dir.join("ui").join("help").join("docs");
    let help_ids = help::all_help_ids();

    // Every registered help entry must have a non-empty .mdx file on disk and unified route.
    for id in &help_ids {
        let mdx_path = docs_dir.join(format!("{id}.mdx"));
        assert!(
            mdx_path.is_file(),
            "missing MDX help file for registered id `{id}` at {}",
            mdx_path.display()
        );
        let content = std::fs::read_to_string(&mdx_path).expect("read mdx");
        assert!(
            !content.trim().is_empty(),
            "MDX help file for `{id}` must not be empty"
        );
        assert_eq!(
            help::help_route_for(id),
            Some(format!("/settings/help?{id}=1")),
            "topic `{id}` must route to unified `/settings/help?{id}=1`"
        );
    }

    // Required core capabilities & built-in complex features.
    for required in [
        "marks",
        "hotkeys",
        "sync",
        "permissions",
        "web-search",
        "calculator",
        "clipboard",
        "files",
    ] {
        assert!(
            help::lookup_help_meta(required).is_some(),
            "missing HELP_INDEX entry for core/feature `{required}`"
        );
    }

    // Every bundled WASM plugin manifest in `plugins/spark-plugin-*/spark-plugin.toml`.
    let release_please_raw =
        std::fs::read_to_string(manifest_dir.join("release-please-config.json"))
            .expect("read release-please-config.json");
    let release_please_cfg: serde_json::Value =
        serde_json::from_str(&release_please_raw).expect("parse release-please-config.json");
    let extra_files = release_please_cfg["packages"]["."]["extra-files"]
        .as_array()
        .expect("release-please-config.json packages['.']['extra-files'] must be an array");
    for item in extra_files {
        let rel_path = item["path"]
            .as_str()
            .expect("extra-files entry must declare string `path`");
        assert!(
            manifest_dir.join(rel_path).is_file(),
            "release-please-config.json extra-files references missing file `{rel_path}`"
        );
    }

    let expected_version = env!("CARGO_PKG_VERSION");
    let plugins_dir = manifest_dir.join("plugins");
    let discovered = spark_plugin_host::discover_plugins(std::slice::from_ref(&plugins_dir));
    let mut plugin_count = 0usize;
    for entry in std::fs::read_dir(&plugins_dir).expect("read plugins dir") {
        let entry = entry.expect("dir entry");
        let toml_path = entry.path().join("spark-plugin.toml");
        if !toml_path.is_file() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let rel_manifest = format!("plugins/{dir_name}/spark-plugin.toml");
        let record = discovered
            .iter()
            .find(|rec| rec.manifest_path == toml_path)
            .unwrap_or_else(|| {
                panic!(
                    "spark_plugin_host::discover_plugins failed to load or deduplicated {}",
                    toml_path.display()
                )
            });
        let id = record.manifest.id.as_str();
        let version = record.manifest.version.as_str();
        assert_eq!(
            version, expected_version,
            "bundled plugin `{id}` ({rel_manifest}) version `{version}` drifted from workspace `{expected_version}`"
        );
        let extra_entry = extra_files
            .iter()
            .find(|item| item["path"].as_str() == Some(rel_manifest.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "bundled plugin manifest `{rel_manifest}` must be listed in release-please-config.json extra-files"
                )
            });
        assert_eq!(
            extra_entry["type"].as_str(),
            Some("toml"),
            "`{rel_manifest}` in release-please-config.json must declare `\"type\": \"toml\"`"
        );
        assert_eq!(
            extra_entry["jsonpath"].as_str(),
            Some("$.version"),
            "`{rel_manifest}` in release-please-config.json must declare `\"jsonpath\": \"$.version\"`"
        );
        assert!(
            help::lookup_help_meta(id).is_some(),
            "bundled plugin `{id}` (from {}) is missing from HELP_INDEX",
            toml_path.display()
        );
        let mdx_path = docs_dir.join(format!("{id}.mdx"));
        assert!(
            mdx_path.is_file(),
            "bundled plugin `{id}` is missing {}",
            mdx_path.display()
        );
        plugin_count += 1;
    }
    assert_eq!(
        discovered.len(),
        plugin_count,
        "discovered plugin count must match on-disk spark-plugin.toml count"
    );
    assert!(
        plugin_count >= 37,
        "expected at least 37 bundled WASM plugins, found {plugin_count}"
    );

    // Unified `/settings/help` route (`app/settings/help/page.{tsx,rs}`) replaces split workaround routes.
    let help_routes_dir = manifest_dir.join("app").join("settings").join("help");
    assert!(
        help_routes_dir.join("page.tsx").is_file() && help_routes_dir.join("page.rs").is_file(),
        "unified help route `app/settings/help/page.{{tsx,rs}}` must exist"
    );
    assert!(
        !help_routes_dir.join("layout.tsx").exists() && !help_routes_dir.join("layout.rs").exists(),
        "legacy split `app/settings/help/layout.{{tsx,rs}}` must be removed"
    );
    for split_dir in [
        "marks", "features", "core", "wasm-1", "wasm-2", "wasm-3", "wasm-4", "wasm-5", "wasm-6",
        "wasm-7", "wasm-8", "wasm-9", "wasm-10",
    ] {
        assert!(
            !help_routes_dir.join(split_dir).exists(),
            "legacy split help route `app/settings/help/{split_dir}` must be removed"
        );
    }

    let registry_path = manifest_dir.join("ui").join("help").join("registry.ts");
    let registry_src = std::fs::read_to_string(&registry_path).expect("read ui/help/registry.ts");
    for id in &help_ids {
        assert!(
            registry_src.contains(&format!("./docs/{id}.mdx")),
            "ui/help/registry.ts does not import `./docs/{id}.mdx`"
        );
        assert!(
            registry_src.contains(&format!("id: '{id}'"))
                || registry_src.contains(&format!("id: \"{id}\"")),
            "ui/help/registry.ts does not register `id: '{id}'` in ALL_HELP_DOCS"
        );
    }
    let registered_count = registry_src
        .lines()
        .filter(|line| line.trim_start().starts_with("{ id:"))
        .count();
    assert_eq!(
        registered_count,
        help_ids.len(),
        "ALL_HELP_DOCS entry count in ui/help/registry.ts must match HELP_INDEX"
    );
}

#[test]
fn help_topics_resolve_from_locale_files_and_ts_sources_have_no_inline_translations() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    assert!(
        !manifest_dir.join("ui").join("i18n").exists(),
        "legacy inline TypeScript translation directory `ui/i18n/` must remain removed"
    );

    for id in help::all_help_ids() {
        let title_key = format!("help.titles.{id}");
        let summary_key = format!("help.summaries.{id}");
        for locale in ["en", "zh-CN"] {
            let title = spark_core::i18n::t_for(locale, &title_key);
            let summary = spark_core::i18n::t_for(locale, &summary_key);
            assert!(
                !title.is_empty() && title != title_key,
                "missing `{title_key}` in locale `{locale}`"
            );
            assert!(
                !summary.is_empty() && summary != summary_key,
                "missing `{summary_key}` in locale `{locale}`"
            );
        }
    }

    // Walk `app/` and `ui/` `.ts`/`.tsx` source files to ensure inline `tx(...)` and CJK literals never return.
    fn collect_ts_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read ts dir") {
            let path = entry.expect("ts dir entry").path();
            if path.file_name().and_then(|n| n.to_str()) == Some(".draki") {
                continue;
            }
            if path.is_dir() {
                collect_ts_files(&path, out);
            } else if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("ts" | "tsx")
            ) {
                out.push(path);
            }
        }
    }

    let mut ts_files = Vec::new();
    collect_ts_files(&manifest_dir.join("app"), &mut ts_files);
    collect_ts_files(&manifest_dir.join("ui"), &mut ts_files);
    assert!(!ts_files.is_empty());

    for file in ts_files {
        let rel = file.strip_prefix(&manifest_dir).unwrap_or(&file);
        let src = std::fs::read_to_string(&file).expect("read ts file");
        assert!(
            !src.contains("tx("),
            "inline bilingual `tx(...)` helper found in {}",
            rel.display()
        );
        assert!(
            !src.chars()
                .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch)),
            "inline CJK translation string found in {}; move translations to locales/*.json",
            rel.display()
        );
    }
}
