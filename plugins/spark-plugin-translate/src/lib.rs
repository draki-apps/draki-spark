#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

pub(crate) struct TranslateQuery {
    pub source: String,
    pub target: String,
    pub text: String,
}

pub(crate) struct ParsedTranslation {
    pub text: String,
    pub warning: bool,
    pub alternatives: Vec<String>,
}

pub(crate) struct Gloss {
    pub part: String,
    pub definition: String,
    pub example: Option<String>,
}

pub(crate) enum TranslateAction {
    Copy(String),
    OpenUrl(String),
}

pub(crate) struct TranslateHit {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub preview: Option<String>,
    pub action: TranslateAction,
    pub source_copy: Option<String>,
    pub score: i64,
}

pub(crate) fn parse_translate_query(terms: &str) -> Option<TranslateQuery> {
    let terms = terms.trim();
    if terms.is_empty() || is_incomplete_pair(terms) {
        return None;
    }
    if let Some((source, target, text)) = split_explicit(terms) {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        return Some(TranslateQuery {
            source,
            target,
            text: text.to_string(),
        });
    }
    if contains_cjk(terms) {
        Some(TranslateQuery {
            source: "zh-CN".into(),
            target: "en".into(),
            text: terms.to_string(),
        })
    } else {
        Some(TranslateQuery {
            source: "en".into(),
            target: "zh-CN".into(),
            text: terms.to_string(),
        })
    }
}

pub(crate) fn contains_cjk(text: &str) -> bool {
    text.chars().any(is_cjk)
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{3040}'..='\u{30FF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{1100}'..='\u{11FF}'
    ) || ('\u{20000}'..='\u{2A6DF}').contains(&ch)
}

fn is_incomplete_pair(terms: &str) -> bool {
    let Some((source, target)) = terms.split_once(':') else {
        return false;
    };
    !terms.chars().any(char::is_whitespace) && is_lang_code(source) && is_lang_code(target)
}

fn split_explicit(terms: &str) -> Option<(String, String, &str)> {
    let (head, rest) = terms.split_once(char::is_whitespace)?;
    let (source, target) = head.split_once(':')?;
    if source.contains(':')
        || target.contains(':')
        || !is_lang_code(source)
        || !is_lang_code(target)
    {
        return None;
    }
    Some((normalize_lang(source), normalize_lang(target), rest))
}

fn is_lang_code(code: &str) -> bool {
    let mut parts = code.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(region) => {
            parts.next().is_none()
                && (2..=3).contains(&region.len())
                && region.chars().all(|ch| ch.is_ascii_alphabetic())
        }
    }
}

fn normalize_lang(code: &str) -> String {
    let mut parts = code.split('-');
    let primary = parts.next().unwrap_or("").to_ascii_lowercase();
    match parts.next() {
        Some(region) => format!("{primary}-{}", region.to_ascii_uppercase()),
        None if primary == "zh" => "zh-CN".into(),
        None => primary,
    }
}

pub(crate) fn is_single_english_word(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {
            chars.all(|ch| ch.is_ascii_alphabetic() || ch == '\'') && text.len() <= 32
        }
        _ => false,
    }
}

pub(crate) fn wants_dictionary(query: &TranslateQuery) -> bool {
    query.source == "en" && is_single_english_word(&query.text)
}

pub(crate) fn mymemory_url(query: &TranslateQuery) -> String {
    let pair = format!("{}|{}", query.source, query.target);
    format!(
        "https://api.mymemory.translated.net/get?q={}&langpair={}",
        url_encode(&query.text),
        url_encode(&pair)
    )
}

pub(crate) fn dictionary_url(word: &str) -> String {
    format!(
        "https://api.dictionaryapi.dev/api/v2/entries/en/{}",
        url_encode(&word.to_ascii_lowercase())
    )
}

pub(crate) fn google_translate_url(query: &TranslateQuery) -> String {
    format!(
        "https://translate.google.com/?sl={}&tl={}&text={}&op=translate",
        url_encode(&google_lang(&query.source)),
        url_encode(&google_lang(&query.target)),
        url_encode(&query.text)
    )
}

pub(crate) fn deepl_url(query: &TranslateQuery) -> String {
    format!(
        "https://www.deepl.com/translator#{}/{}/{}",
        deepl_lang(&query.source),
        deepl_lang(&query.target),
        url_encode(&query.text)
    )
}

fn google_lang(code: &str) -> String {
    if code.eq_ignore_ascii_case("zh") {
        "zh-CN".into()
    } else {
        code.to_string()
    }
}

fn deepl_lang(code: &str) -> String {
    code.split('-').next().unwrap_or(code).to_ascii_lowercase()
}

pub(crate) fn url_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => {
                out.push('%');
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
    }
    out
}

pub(crate) fn translation_from_http(status: u16, body: &[u8]) -> Result<ParsedTranslation, String> {
    if !(200..300).contains(&status) {
        if let Ok(parsed) = parse_mymemory(body)
            && (parsed.warning || !parsed.text.is_empty())
        {
            return Ok(parsed);
        }
        return Err(format!("translation http {status}"));
    }
    parse_mymemory(body)
}

pub(crate) fn parse_mymemory(body: &[u8]) -> Result<ParsedTranslation, String> {
    let value: serde_json::Value =
        serde_json::from_slice(strip_bom(body)).map_err(|err| err.to_string())?;
    let text = value
        .get("responseData")
        .and_then(|data| data.get("translatedText"))
        .and_then(|text| text.as_str())
        .map(unescape_basic)
        .unwrap_or_default();
    let text = text.trim().to_string();
    if text.is_empty() {
        let status = value
            .get("responseStatus")
            .and_then(|status| status.as_i64())
            .unwrap_or(0);
        return Err(format!("empty translation (status {status})"));
    }
    let warning = is_mymemory_warning(&text);
    let mut alternatives = Vec::new();
    if let Some(matches) = value.get("matches").and_then(|matches| matches.as_array()) {
        for item in matches {
            let Some(candidate) = item.get("translation").and_then(|text| text.as_str()) else {
                continue;
            };
            let candidate = unescape_basic(candidate);
            let candidate = candidate.trim();
            if candidate.is_empty() || candidate == text || is_mymemory_warning(candidate) {
                continue;
            }
            if alternatives
                .iter()
                .any(|existing: &String| existing == candidate)
            {
                continue;
            }
            alternatives.push(candidate.to_string());
            if alternatives.len() == 3 {
                break;
            }
        }
    }
    Ok(ParsedTranslation {
        text,
        warning,
        alternatives,
    })
}

fn is_mymemory_warning(text: &str) -> bool {
    let upper = text.to_ascii_uppercase();
    upper.contains("MYMEMORY WARNING") || upper.contains("QUERY LENGTH LIMIT")
}

pub(crate) fn parse_dictionary(body: &[u8]) -> Option<Vec<Gloss>> {
    let value: serde_json::Value = serde_json::from_slice(strip_bom(body)).ok()?;
    let entries = value.as_array()?;
    let mut glosses = Vec::new();
    for entry in entries {
        let Some(meanings) = entry
            .get("meanings")
            .and_then(|meanings| meanings.as_array())
        else {
            continue;
        };
        for meaning in meanings {
            let part = meaning
                .get("partOfSpeech")
                .and_then(|part| part.as_str())
                .unwrap_or("word");
            let Some(definitions) = meaning.get("definitions").and_then(|defs| defs.as_array())
            else {
                continue;
            };
            for definition in definitions {
                let Some(text) = definition.get("definition").and_then(|item| item.as_str()) else {
                    continue;
                };
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let example = definition
                    .get("example")
                    .and_then(|item| item.as_str())
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .map(ToOwned::to_owned);
                glosses.push(Gloss {
                    part: part.to_string(),
                    definition: text.to_string(),
                    example,
                });
                if glosses.len() == 3 {
                    return Some(glosses);
                }
            }
        }
    }
    if glosses.is_empty() {
        None
    } else {
        Some(glosses)
    }
}

fn strip_bom(body: &[u8]) -> &[u8] {
    body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)
}

fn unescape_basic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let decoded = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "amp" => Some('&'),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub(crate) fn usage_hits() -> Vec<TranslateHit> {
    vec![TranslateHit {
        id: "tr-usage".into(),
        title: "Translate text".into(),
        subtitle: "Auto zh-CN ↔ en · explicit: en:ja hello".into(),
        badge: Some("TR".into()),
        preview: Some("en:ja hello".into()),
        action: TranslateAction::Copy("en:ja hello".into()),
        source_copy: None,
        score: 100,
    }]
}

pub(crate) fn build_translate_hits(
    query: &TranslateQuery,
    translation: Option<&ParsedTranslation>,
    glosses: &[Gloss],
    fetch_error: Option<&str>,
    limit: u32,
) -> Vec<TranslateHit> {
    let mut head = Vec::new();
    match translation {
        Some(parsed) if parsed.warning => {
            head.push(TranslateHit::new(
                "tr-warning",
                "Translation unavailable",
                &parsed.text,
                Some("LIMIT".into()),
                TranslateAction::Copy(parsed.text.clone()),
                600,
            ));
        }
        Some(parsed) => {
            head.push(
                TranslateHit::new(
                    "tr-main",
                    &parsed.text,
                    &format!("{} → {} · MyMemory", query.source, query.target),
                    Some(format!("{}→{}", query.source, query.target)),
                    TranslateAction::Copy(parsed.text.clone()),
                    1_000,
                )
                .with_source_copy(query.text.clone()),
            );
            for (index, gloss) in glosses.iter().enumerate() {
                let subtitle = match &gloss.example {
                    Some(example) => {
                        format!("({}) {} · e.g. {example}", gloss.part, gloss.definition)
                    }
                    None => format!("({}) {}", gloss.part, gloss.definition),
                };
                head.push(TranslateHit::new(
                    &format!("tr-def-{index}"),
                    &format!("{} · {}", query.text, gloss.part),
                    &subtitle,
                    Some("EN".into()),
                    TranslateAction::Copy(gloss.definition.clone()),
                    900 - index as i64,
                ));
            }
            for (index, alt) in parsed.alternatives.iter().enumerate() {
                head.push(TranslateHit::new(
                    &format!("tr-alt-{index}"),
                    alt,
                    &format!("Alternative · {} → {}", query.source, query.target),
                    Some("ALT".into()),
                    TranslateAction::Copy(alt.clone()),
                    800 - index as i64,
                ));
            }
        }
        None => {
            let subtitle =
                fetch_error.unwrap_or("Offline or rate-limited. Open a translator instead.");
            head.push(TranslateHit::new(
                "tr-offline",
                "Translation unavailable",
                subtitle,
                Some("OFFLINE".into()),
                TranslateAction::Copy(subtitle.to_string()),
                500,
            ));
        }
    }
    let fallbacks = fallback_hits(query);
    apply_limit(head, fallbacks, bounded_limit(limit, 8, 12))
}

fn fallback_hits(query: &TranslateQuery) -> Vec<TranslateHit> {
    let direction = format!("{} → {}", query.source, query.target);
    vec![
        TranslateHit::new(
            "tr-google",
            "Open in Google Translate",
            &direction,
            Some("WEB".into()),
            TranslateAction::OpenUrl(google_translate_url(query)),
            200,
        )
        .with_preview(query.text.clone()),
        TranslateHit::new(
            "tr-deepl",
            "Open in DeepL",
            &direction,
            Some("WEB".into()),
            TranslateAction::OpenUrl(deepl_url(query)),
            190,
        )
        .with_preview(query.text.clone()),
    ]
}

impl TranslateHit {
    fn new(
        id: &str,
        title: &str,
        subtitle: &str,
        badge: Option<String>,
        action: TranslateAction,
        score: i64,
    ) -> Self {
        let preview = match &action {
            TranslateAction::Copy(text) => Some(text.clone()),
            TranslateAction::OpenUrl(_) => None,
        };
        Self {
            id: id.into(),
            title: one_line(title, 90),
            subtitle: one_line(subtitle, 140),
            badge,
            preview,
            action,
            source_copy: None,
            score,
        }
    }

    fn with_source_copy(mut self, source: String) -> Self {
        self.source_copy = Some(source);
        self
    }

    fn with_preview(mut self, preview: String) -> Self {
        self.preview = Some(preview);
        self
    }
}

fn apply_limit(
    head: Vec<TranslateHit>,
    tail: Vec<TranslateHit>,
    limit: usize,
) -> Vec<TranslateHit> {
    if head.len() + tail.len() <= limit {
        let mut out = head;
        out.extend(tail);
        return out;
    }
    if limit <= tail.len() {
        let mut out = Vec::new();
        if let Some(primary) = head.into_iter().next() {
            out.push(primary);
        }
        let rest = limit.saturating_sub(out.len());
        out.extend(tail.into_iter().take(rest));
        return out;
    }
    let keep_head = limit - tail.len();
    let mut out = head;
    out.truncate(keep_head);
    out.extend(tail);
    out
}

fn bounded_limit(limit: u32, default: usize, max: usize) -> usize {
    let chosen = if limit == 0 {
        default
    } else {
        usize::try_from(limit).unwrap_or(max)
    };
    chosen.clamp(1, max)
}

fn one_line(value: &str, max_chars: usize) -> String {
    let flat = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (index, ch) in flat.chars().enumerate() {
        if index >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

#[cfg(target_arch = "wasm32")]
mod guest {
    use super::{
        TranslateAction, TranslateHit, build_translate_hits, dictionary_url, mymemory_url,
        parse_dictionary, parse_translate_query, translation_from_http, usage_hits,
        wants_dictionary,
    };

    wit_bindgen::generate!({
        path: "../../crates/spark-plugin-host/wit",
        world: "spark-plugin",
    });

    use draki::spark_plugin::host;
    use draki::spark_plugin::types::{ActionKind, HttpHeader, HttpRequest, ItemAction};

    struct TranslatePlugin;

    fn copy_action(id: &str, label: &str, hint: &str, text: &str) -> ItemAction {
        ItemAction {
            id: id.into(),
            label: label.into(),
            shortcut_hint: hint.into(),
            kind: ActionKind::CopyText,
            target: text.into(),
        }
    }

    fn open_action(url: &str) -> ItemAction {
        ItemAction {
            id: "open".into(),
            label: "Open".into(),
            shortcut_hint: "↩".into(),
            kind: ActionKind::OpenUrl,
            target: url.into(),
        }
    }

    fn to_item(hit: TranslateHit) -> ResultItem {
        let (primary, secondary) = match hit.action {
            TranslateAction::Copy(text) => {
                let secondary = hit
                    .source_copy
                    .map(|source| vec![copy_action("copy-source", "Copy Source", "⌘C", &source)])
                    .unwrap_or_default();
                (copy_action("copy", "Copy", "↩", &text), secondary)
            }
            TranslateAction::OpenUrl(url) => (open_action(&url), Vec::new()),
        };
        ResultItem {
            id: hit.id,
            title: hit.title,
            subtitle: hit.subtitle,
            icon_key: "globe".into(),
            badge: hit.badge,
            path: None,
            preview_text: hit.preview,
            autocomplete: None,
            score: hit.score,
            primary_action: primary,
            secondary_actions: secondary,
        }
    }

    fn http_get(url: &str) -> HttpRequest {
        HttpRequest {
            method: "GET".into(),
            url: url.into(),
            headers: vec![
                HttpHeader {
                    name: "Accept".into(),
                    value: "application/json".into(),
                },
                HttpHeader {
                    name: "User-Agent".into(),
                    value: "draki-spark/0.1".into(),
                },
            ],
            body: None,
            timeout_ms: Some(2_500),
        }
    }

    impl Guest for TranslatePlugin {
        fn info() -> PluginInfo {
            PluginInfo {
                id: "translate".into(),
                name: "Translate".into(),
                version: env!("CARGO_PKG_VERSION").into(),
                description: "Translate between English and Chinese with dictionary lookups".into(),
                default_trigger: "tr".into(),
                icon_key: "globe".into(),
                accent_hex: "#10B981".into(),
                placeholder: "Text to translate, or en:ja hello".into(),
            }
        }

        fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            let Some(request) = parse_translate_query(&input.terms) else {
                return Ok(usage_hits().into_iter().map(to_item).collect());
            };
            let response = host::http_fetch(&http_get(&mymemory_url(&request)));
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            let (translation, fetch_error) = match response {
                Ok(response) => match translation_from_http(response.status, &response.body) {
                    Ok(parsed) => (Some(parsed), None),
                    Err(err) => {
                        host::log(
                            "warn",
                            &format!("mymemory status {}: {err}", response.status),
                        );
                        (None, Some(err))
                    }
                },
                Err(err) => {
                    host::log("warn", &format!("mymemory fetch failed: {err}"));
                    (None, Some(err))
                }
            };
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            let glosses = if translation.as_ref().is_some_and(|item| !item.warning)
                && wants_dictionary(&request)
            {
                let response = host::http_fetch(&http_get(&dictionary_url(&request.text)));
                if host::is_canceled() {
                    return Ok(Vec::new());
                }
                match response {
                    Ok(response) if response.status == 200 => {
                        parse_dictionary(&response.body).unwrap_or_default()
                    }
                    Ok(response) => {
                        host::log("warn", &format!("dictionary status {}", response.status));
                        Vec::new()
                    }
                    Err(err) => {
                        host::log("warn", &format!("dictionary fetch failed: {err}"));
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            };
            if host::is_canceled() {
                return Ok(Vec::new());
            }
            Ok(build_translate_hits(
                &request,
                translation.as_ref(),
                &glosses,
                fetch_error.as_deref(),
                input.limit,
            )
            .into_iter()
            .map(to_item)
            .collect())
        }

        fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
            Err(format!("unsupported action `{action_id}`"))
        }
    }

    export!(TranslatePlugin);
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let parsed = parse_mymemory(
            br#"{"responseData":{"translatedText":"Hello &amp; &#39;world&#x21;"}}"#,
        )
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
}
