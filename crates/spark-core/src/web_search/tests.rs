use super::url_template::{MAX_WEB_SEARCH_CONFIG_BYTES, apply_template};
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
    assert_eq!(
        url_of(&item).split_once('?').map(|(_, q)| q),
        Some("q=a%20b%26c")
    );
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
    assert!(url_of(&items[0]).contains("gg%20rust"));
    assert!(items[0].title.contains("gg rust"));
    assert!(items.windows(2).all(|pair| pair[0].score > pair[1].score));

    let encoded = registry.fallback_items("a b&c");
    assert!(url_of(&encoded[0]).contains("a%20b%26c"));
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
    assert_eq!(
        url_of(&item).split_once('?').map(|(_, q)| q),
        Some("q=zig%20%26%20zag")
    );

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

#[test]
fn rejects_non_http_schemes_and_control_characters_in_custom_templates() {
    let base_https = "https://example.com/search?q=%s";
    let base_http = base_https.replacen("https", "http", 1);
    let upper_https = base_https.replacen("https", "HTTPS", 1);
    let smb_tpl = base_https.replacen("https", "smb", 1);
    let ftp_tpl = base_https.replacen("https", "ftp", 1);
    let app_tpl = base_https.replacen("https", "custom-app", 1);
    let file_tpl = format!("{}:{}", "file", "///etc/passwd");
    let js_tpl = format!("{}:{}", "javascript", "alert(1)");
    let js_upper = format!("{}:{}", "JAVASCRIPT", "alert('%s')");
    let data_tpl = format!("{}:{}", "data", "text/html,hi");
    let lf_tpl = format!("{base_https}\nX-Injected:1");
    let cr_tpl = format!("{base_https}\r");
    let nul_tpl = format!("{base_https}\0");
    let space_tpl = base_https.replacen("search", "search here", 1);

    for bad in [
        js_tpl.as_str(),
        js_upper.as_str(),
        file_tpl.as_str(),
        data_tpl.as_str(),
        smb_tpl.as_str(),
        ftp_tpl.as_str(),
        app_tpl.as_str(),
        "https://",
        "http://",
        lf_tpl.as_str(),
        cr_tpl.as_str(),
        nul_tpl.as_str(),
        space_tpl.as_str(),
    ] {
        assert!(
            !is_allowed_search_url_template(bad),
            "unsafe template must be rejected: {bad:?}"
        );
    }

    assert!(is_allowed_search_url_template(&base_http));
    assert!(is_allowed_search_url_template(&upper_https));

    let dir = tempfile::tempdir().unwrap();
    let mixed = dir.path().join("mixed.json");
    let padded_upper = format!("  {upper_https}  ");
    let mixed_json = serde_json::json!([
        {"id":"js","name":"EvilJS","keyword":"js","url_template":js_tpl,"icon_key":"x","accent_hex":"#000","is_fallback":true},
        {"id":"file","name":"EvilFile","keyword":"fl","url_template":file_tpl,"icon_key":"x","accent_hex":"#000","is_fallback":true},
        {"id":"data","name":"EvilData","keyword":"dt","url_template":data_tpl,"icon_key":"x","accent_hex":"#000","is_fallback":true},
        {"id":"smb","name":"EvilSmb","keyword":"sm","url_template":smb_tpl,"icon_key":"x","accent_hex":"#000","is_fallback":true},
        {"id":"valid","name":"ValidSearch","keyword":"vs","url_template":padded_upper,"icon_key":"globe","accent_hex":"#FFB300","is_fallback":true}
    ]);
    std::fs::write(&mixed, mixed_json.to_string()).unwrap();
    let loaded = WebSearchRegistry::load_or_default(&mixed);
    assert_eq!(loaded.engines().len(), 1);
    assert_eq!(loaded.engines()[0].id, "valid");
    assert_eq!(loaded.engines()[0].url_template, base_https);
    assert!(loaded.match_trigger("js test").is_none());

    let all_bad = dir.path().join("all-bad.json");
    let all_bad_json = serde_json::json!([
        {"id":"js","name":"Evil","keyword":"gg","url_template":js_tpl,"icon_key":"x","accent_hex":"#000","is_fallback":true}
    ]);
    std::fs::write(&all_bad, all_bad_json.to_string()).unwrap();
    let fallback = WebSearchRegistry::load_or_default(&all_bad);
    assert_eq!(fallback.engines().len(), 5);
    assert_eq!(fallback.engines()[0].id, "google");
}

#[test]
fn rfc3986_encodes_reserved_cjk_emoji_and_percent_without_double_encoding() {
    let registry = registry();
    let (_, item) = registry
        .match_trigger("gg C# & C++? 100% #1 中文 🦀")
        .unwrap();
    assert_eq!(
        url_of(&item).split_once('?').map(|(_, q)| q),
        Some("q=C%23%20%26%20C%2B%2B%3F%20100%25%20%231%20%E4%B8%AD%E6%96%87%20%F0%9F%A6%80")
    );

    assert_eq!(encode_query_rfc3986("Az09-._~"), "Az09-._~");

    let multi_tpl = format!("{}{}", "https://example.com/search?q=%s", "&echo=%s");
    let multi = apply_template(&multi_tpl, "%s & 50%");
    assert_eq!(
        multi.split_once('?').map(|(_, q)| q),
        Some("q=%25s%20%26%2050%25&echo=%25s%20%26%2050%25")
    );
}

#[test]
fn oversized_or_binary_web_search_config_falls_back_to_defaults() {
    let dir = tempfile::tempdir().unwrap();

    let dir_path = dir.path().join("as_dir.json");
    std::fs::create_dir(&dir_path).unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&dir_path)
            .engines()
            .len(),
        5
    );

    let binary = dir.path().join("binary.json");
    std::fs::write(&binary, [0xFF, 0xFE, 0x00, 0x80]).unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&binary).engines()[0].id,
        "google"
    );

    let huge = dir.path().join("huge.json");
    let payload = serde_json::json!([{
        "id": "x",
        "name": "a".repeat(MAX_WEB_SEARCH_CONFIG_BYTES + 1024),
        "keyword": "x",
        "url_template": "https://example.com/?q=%s",
        "icon_key": "x",
        "accent_hex": "#000",
        "is_fallback": true,
    }])
    .to_string();
    std::fs::write(&huge, payload).unwrap();
    assert_eq!(
        WebSearchRegistry::load_or_default(&huge).engines()[0].id,
        "google"
    );
}
