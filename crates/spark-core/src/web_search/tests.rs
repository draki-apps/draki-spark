use super::*;

fn registry() -> WebSearchRegistry {
    WebSearchRegistry::with_defaults()
}

fn url_of(item: &SearchItem) -> String {
    match &item.primary_action {
        ItemAction::OpenUrl { url } => url.clone(),
        other => panic!("expected OpenUrl, got {other:?}"),
    }
}

#[test]
fn defaults_use_the_builtin_catalog() {
    let engines = registry().engines().to_vec();
    let ids: Vec<_> = engines.iter().map(|engine| engine.id.as_str()).collect();
    assert_eq!(
        ids,
        ["google", "duckduckgo", "github", "wikipedia", "youtube"]
    );
    assert_eq!(engines[0].keyword, "gg");
    assert_eq!(engines[0].icon_key, "google");
    assert_eq!(engines[0].accent_hex, "#4285F4");
    assert_eq!(
        engines[0].url_template,
        "https://www.google.com/search?q=%s"
    );
    assert!(engines[0].is_fallback);
    assert_eq!(engines[1].keyword, "ddg");
    assert_eq!(engines[1].icon_key, "duckduckgo");
    assert_eq!(engines[1].accent_hex, "#DE5833");
    assert!(engines[1].is_fallback);
    assert_eq!(engines[2].keyword, "gh");
    assert!(!engines[2].is_fallback);
    assert_eq!(engines[3].keyword, "wiki");
    assert_eq!(engines[3].icon_key, "wiki");
    assert_eq!(engines[3].accent_hex, "#6366F1");
    assert!(engines[3].is_fallback);
    assert_eq!(engines[4].keyword, "yt");
    assert_eq!(engines[4].accent_hex, "#FF0000");
    assert!(!engines[4].is_fallback);
}

#[test]
fn bare_keywords_match_before_space() {
    let registry = registry();
    let (google, item) = registry.match_trigger("gg").unwrap();
    assert_eq!(google.kind, TriggerKind::WebGoogle);
    assert_eq!(google.keyword, "gg");
    assert_eq!(google.label, "Google");
    assert_eq!(google.icon_key, "google");
    assert_eq!(google.accent_hex, "#4285F4");
    assert_eq!(google.placeholder, "Search Google");
    assert_eq!(item.title, "Search Google");
    assert!(url_of(&item).ends_with("q="));
    assert_eq!(item.kind, ItemKind::WebSearch);

    let (google, _) = registry.match_trigger("  GG  ").unwrap();
    assert_eq!(google.kind, TriggerKind::WebGoogle);
    assert_eq!(google.keyword, "gg");

    let (duck, _) = registry.match_trigger("ddg").unwrap();
    assert_eq!(duck.kind, TriggerKind::WebDuckDuckGo);
    assert_eq!(duck.icon_key, "duckduckgo");

    assert!(registry.match_trigger("gga").is_none());
    assert!(registry.match_trigger("google").is_none());
    assert!(registry.match_trigger("   ").is_none());
}

#[test]
fn encodes_the_query_and_maps_builtin_kinds() {
    let registry = registry();
    let (_, item) = registry.match_trigger("gg a b&c").unwrap();
    assert_eq!(item.title, "Search Google for a b&c");
    assert_eq!(url_of(&item), "https://www.google.com/search?q=a+b%26c");
    assert_eq!(item.subtitle, url_of(&item));
    match &item.secondary_actions[0].action {
        ItemAction::CopyText { text } => assert_eq!(text, &url_of(&item)),
        other => panic!("expected CopyText, got {other:?}"),
    }
    assert_eq!(item.secondary_actions[0].label, "Copy URL");

    assert_eq!(
        registry.match_trigger("gh tokio").unwrap().0.kind,
        TriggerKind::WebGitHub
    );
    assert_eq!(
        registry.match_trigger("wiki rust").unwrap().0.kind,
        TriggerKind::WebWiki
    );
    assert_eq!(
        registry.match_trigger("yt cats").unwrap().0.kind,
        TriggerKind::WebYoutube
    );
    let (_, youtube) = registry.match_trigger("yt cats").unwrap();
    assert_eq!(
        url_of(&youtube),
        "https://www.youtube.com/results?search_query=cats"
    );
}

#[test]
fn fallback_uses_only_fallback_engines_and_the_whole_query() {
    let registry = registry();
    assert!(registry.fallback_items("   ").is_empty());
    let items = registry.fallback_items("gg rust");
    let icons: Vec<_> = items.iter().map(|item| item.icon_key.as_str()).collect();
    assert_eq!(icons, ["google", "duckduckgo", "wiki"]);
    assert!(url_of(&items[0]).contains("gg+rust"));
    assert!(items[0].title.contains("gg rust"));
    assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

    let encoded = registry.fallback_items("a b&c");
    assert!(url_of(&encoded[0]).contains("a+b%26c"));
}

#[test]
fn custom_engines_round_trip_and_invalid_files_use_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.json");
    assert_eq!(
        WebSearchRegistry::load_or_default(&missing).engines().len(),
        5
    );

    let empty = dir.path().join("empty.json");
    std::fs::write(&empty, "  \n").unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&empty).engines().len(),
        5
    );

    let invalid = dir.path().join("bad.json");
    std::fs::write(&invalid, "{").unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&invalid).engines()[0].id,
        "google"
    );

    let blank = dir.path().join("blank.json");
    std::fs::write(&blank, "[]").unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&blank).engines().len(),
        5
    );

    let empty_object = dir.path().join("empty-object.json");
    std::fs::write(&empty_object, r#"{"engines":[]}"#).unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&empty_object)
            .engines()
            .len(),
        5
    );

    let array = dir.path().join("array.json");
    std::fs::write(
            &array,
            r##"[{"id":"custom","name":"Custom","keyword":"cstm","url_template":"https://example.com/search?q=%s","icon_key":"custom","accent_hex":"#112233","is_fallback":true}]"##,
        )
        .unwrap();
    let loaded = WebSearchRegistry::load_or_default(&array);
    assert_eq!(loaded.engines().len(), 1);
    let (badge, item) = loaded.match_trigger("cstm zig & zag").unwrap();
    assert_eq!(badge.kind, TriggerKind::WebCustom);
    assert_eq!(badge.keyword, "cstm");
    assert_eq!(url_of(&item), "https://example.com/search?q=zig+%26+zag");

    let object = dir.path().join("object.json");
    std::fs::write(
            &object,
            r##"{"engines":[{"id":"custom","name":"Object","keyword":"obj","url_template":"https://example.com/?q=%s","icon_key":"object","accent_hex":"#000000","is_fallback":false}]}"##,
        )
        .unwrap();
    let loaded = WebSearchRegistry::load_or_default(&object);
    assert_eq!(loaded.engines()[0].name, "Object");
    assert!(loaded.fallback_items("obj query").is_empty());

    let toml_path = dir.path().join("engines.toml");
    std::fs::write(
        &toml_path,
        r##"
[[engines]]
id = "custom"
name = "Toml"
keyword = "toml"
url_template = "https://example.com/t?q=%s"
icon_key = "toml"
accent_hex = "#ABCDEF"
is_fallback = true
"##,
    )
    .unwrap();
    let loaded = WebSearchRegistry::load_or_default(&toml_path);
    assert_eq!(loaded.engines()[0].keyword, "toml");
    let (badge, _) = loaded.match_trigger("TOML").unwrap();
    assert_eq!(badge.kind, TriggerKind::WebCustom);
    assert_eq!(badge.label, "Toml");
}
