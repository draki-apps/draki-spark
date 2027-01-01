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

pub(crate) fn is_cjk(ch: char) -> bool {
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

pub(crate) fn is_incomplete_pair(terms: &str) -> bool {
    let Some((source, target)) = terms.split_once(':') else {
        return false;
    };
    !terms.chars().any(char::is_whitespace) && is_lang_code(source) && is_lang_code(target)
}

pub(crate) fn split_explicit(terms: &str) -> Option<(String, String, &str)> {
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

pub(crate) fn is_lang_code(code: &str) -> bool {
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

pub(crate) fn normalize_lang(code: &str) -> String {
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

pub(crate) fn google_lang(code: &str) -> String {
    if code.eq_ignore_ascii_case("zh") {
        "zh-CN".into()
    } else {
        code.to_string()
    }
}

pub(crate) fn deepl_lang(code: &str) -> String {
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
