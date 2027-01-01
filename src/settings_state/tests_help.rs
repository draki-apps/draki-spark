use super::super::*;
use super::*;

#[test]
fn help_navigation_and_escape_state_transitions() {
    let mut state = State::default();
    assert!(state.help_topic.is_empty());
    assert!(!state.help_found);

    // Empty topic opens the Help directory index.
    state.open_help("  ".to_string());
    assert_eq!(state.help_topic, "index");
    assert!(state.help_found);
    assert_eq!(state.help_title_en, "Help & Guides");
    assert_eq!(state.help_title_zh, "帮助文档");

    // Known topic (case-insensitive) populates metadata cleanly.
    state.open_help("MARKS".to_string());
    assert_eq!(state.help_topic, "marks");
    assert!(state.help_found);
    assert_eq!(state.help_title_en, "Global Single-Letter Marks");
    assert_eq!(state.help_trigger, "mk / '");

    // Escape closes Help back to Settings instead of closing Settings.
    state.handle_escape();
    assert!(state.help_topic.is_empty());
    assert!(!state.help_found);

    // Unknown third-party plugin ID marks `help_found = false` for graceful fallback.
    state.open_help("custom-third-party".to_string());
    assert_eq!(state.help_topic, "custom-third-party");
    assert!(!state.help_found);

    state.close_help();
    assert!(state.help_topic.is_empty());
}

#[test]
fn every_core_and_bundled_plugin_has_help_index_and_mdx_file() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let docs_dir = manifest_dir.join("ui").join("help").join("docs");
    let help_ids = help::all_help_ids();

    // Every registered help entry must have a non-empty .mdx file on disk.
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
    let plugins_dir = manifest_dir.join("plugins");
    let mut plugin_count = 0usize;
    for entry in std::fs::read_dir(&plugins_dir).expect("read plugins dir") {
        let entry = entry.expect("dir entry");
        let toml_path = entry.path().join("spark-plugin.toml");
        if !toml_path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&toml_path).expect("read spark-plugin.toml");
        let id = raw
            .lines()
            .find_map(|line| {
                let trimmed = line.trim();
                trimmed
                    .strip_prefix("id = \"")
                    .and_then(|rest| rest.strip_suffix('"'))
            })
            .unwrap_or_else(|| panic!("could not parse plugin id from {}", toml_path.display()));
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
    assert!(
        plugin_count >= 35,
        "expected at least 35 bundled WASM plugins, found {plugin_count}"
    );

    // Every registered help entry must map to an existing grouped route page containing its ID.
    let help_routes_dir = manifest_dir.join("app").join("settings").join("help");
    for (id, group) in help::all_help_routes() {
        let route_page = help_routes_dir.join(group).join("page.tsx");
        assert!(
            route_page.is_file(),
            "missing help route page for `{id}` at {}",
            route_page.display()
        );
        let page_src = std::fs::read_to_string(&route_page).expect("read route page");
        assert!(
            page_src.contains(&format!("'{id}'")) || page_src.contains(&format!("\"{id}\"")),
            "help route page {} does not register topic `{id}`",
            route_page.display()
        );
    }
}
