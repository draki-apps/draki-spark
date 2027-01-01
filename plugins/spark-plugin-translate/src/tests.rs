use super::hits::*;
use super::parse::*;
use super::query::*;

fn sample_query(text: &str) -> TranslateQuery {
    parse_translate_query(text).unwrap()
}

#[test]
fn detects_direction_and_explicit_pairs() {
    let zh = sample_query("你好");
    assert_eq!(zh.source, "zh-CN");
    assert_eq!(zh.target, "en");
    let en = sample_query("hello");
    assert_eq!(
        (en.source.as_str(), en.target.as_str(), en.text.as_str()),
        ("en", "zh-CN", "hello")
    );
    let ja = sample_query("en:ja hello");
    assert_eq!(
        (ja.source.as_str(), ja.target.as_str(), ja.text.as_str()),
        ("en", "ja", "hello")
    );
    let flipped = sample_query("ZH-cn:EN 测试");
    assert_eq!(flipped.source, "zh-CN");
    assert_eq!(flipped.target, "en");
    assert_eq!(flipped.text, "测试");
    assert!(parse_translate_query("en:ja").is_none());
    assert!(parse_translate_query("   ").is_none());
    let plain = sample_query("notlang:xx hello");
    assert_eq!(plain.source, "en");
    assert!(plain.text.contains("notlang"));
    assert!(contains_cjk("こんにちは"));
    assert!(!contains_cjk("hello"));
}

#[test]
fn builds_remote_urls() {
    let query = sample_query("hello");
    assert_eq!(
        mymemory_url(&query),
        "https://api.mymemory.translated.net/get?q=hello&langpair=en%7Czh-CN"
    );
    assert_eq!(
        dictionary_url("Hello"),
        "https://api.dictionaryapi.dev/api/v2/entries/en/hello"
    );
    assert!(google_translate_url(&query).contains("sl=en"));
    assert!(google_translate_url(&query).contains("tl=zh-CN"));
    assert!(google_translate_url(&query).contains("text=hello"));
    assert_eq!(
        deepl_url(&query),
        "https://www.deepl.com/translator#en/zh/hello"
    );
    assert_eq!(url_encode("a b/你好"), "a%20b%2F%E4%BD%A0%E5%A5%BD");
    assert!(wants_dictionary(&query));
    assert!(!wants_dictionary(&sample_query("hello world")));
    assert!(!wants_dictionary(&sample_query("你好")));
}

#[test]
fn parses_mymemory_and_dictionary() {
    let body = br#"{"responseData":{"translatedText":"&#20320;&#x597D;","match":1},"responseStatus":200,"matches":[{"translation":"&#20320;&#22909;"},{"translation":"&lt;hi&gt;"},{"translation":"MYMEMORY WARNING: limit"}]}"#;
    let parsed = parse_mymemory(body).unwrap();
    assert_eq!(parsed.text, "你好");
    assert_eq!(parsed.alternatives, vec!["<hi>".to_string()]);
    assert!(!parsed.warning);
    let warning = parse_mymemory(br#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS"}}"#).unwrap();
    assert!(warning.warning);
    let glosses = parse_dictionary(br#"[{"word":"rocket","meanings":[{"partOfSpeech":"noun","definitions":[{"definition":"A projectile vehicle.","example":"They launched a rocket."},{"definition":"To move quickly."}]}]}]"#).unwrap();
    assert_eq!(glosses[0].part, "noun");
    assert_eq!(glosses[0].definition, "A projectile vehicle.");
    assert_eq!(
        glosses[0].example.as_deref(),
        Some("They launched a rocket.")
    );
    assert_eq!(glosses[1].definition, "To move quickly.");
    assert!(parse_dictionary(br#"{"title":"No Definitions Found"}"#).is_none());
    let via_http = translation_from_http(200, body).unwrap();
    assert_eq!(via_http.text, parsed.text);
    assert!(translation_from_http(503, b"nope").is_err());
    let limited = translation_from_http(
        429,
        br#"{"responseData":{"translatedText":"MYMEMORY WARNING: limit"}}"#,
    )
    .unwrap();
    assert!(limited.warning);
}

#[test]
fn decodes_named_and_numeric_html_entities() {
    let parsed =
        parse_mymemory(br#"{"responseData":{"translatedText":"Hello &amp; &#39;world&#x21;"}}"#)
            .unwrap();
    assert_eq!(parsed.text, "Hello & 'world!");
}

#[test]
fn hits_include_fallbacks_online_and_offline() {
    let query = sample_query("hello");
    let translation = ParsedTranslation {
        text: "你好".into(),
        warning: false,
        alternatives: vec!["您好".into()],
    };
    let glosses = vec![Gloss {
        part: "noun".into(),
        definition: "A greeting.".into(),
        example: None,
    }];
    let hits = build_translate_hits(&query, Some(&translation), &glosses, None, 8);
    assert_eq!(hits[0].title, "你好");
    assert_eq!(hits[0].badge.as_deref(), Some("en→zh-CN"));
    assert!(matches!(&hits[0].action, TranslateAction::Copy(text) if text == "你好"));
    assert_eq!(hits[0].source_copy.as_deref(), Some("hello"));
    assert!(
        hits.iter()
            .any(|hit| hit.id == "tr-def-0" && hit.subtitle.contains("A greeting."))
    );
    assert!(hits.iter().any(|hit| hit.id == "tr-alt-0"));
    assert!(hits.iter().any(|hit| hit.id == "tr-google"));
    assert!(hits.iter().any(|hit| hit.id == "tr-deepl"));
    let limited = build_translate_hits(&query, Some(&translation), &glosses, None, 3);
    assert_eq!(limited.len(), 3);
    assert_eq!(limited[0].id, "tr-main");
    assert_eq!(limited[1].id, "tr-google");
    assert_eq!(limited[2].id, "tr-deepl");
    let offline = build_translate_hits(&query, None, &[], Some("network down"), 8);
    assert_eq!(offline[0].id, "tr-offline");
    assert!(offline[0].subtitle.contains("network down"));
    assert!(
        matches!(&offline[1].action, TranslateAction::OpenUrl(url) if url.contains("translate.google.com"))
    );
    assert!(
        matches!(&offline[2].action, TranslateAction::OpenUrl(url) if url.contains("deepl.com"))
    );
    let usage = usage_hits();
    assert_eq!(usage[0].id, "tr-usage");
    assert!(matches!(&usage[0].action, TranslateAction::Copy(text) if text == "en:ja hello"));
    assert!(usage[0].preview.is_some());
    assert!(
        offline
            .iter()
            .all(|hit| hit.score > 0 && hit.badge.is_some())
    );
}
