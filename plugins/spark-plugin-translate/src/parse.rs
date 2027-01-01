use crate::query::{Gloss, ParsedTranslation};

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

pub(crate) fn is_mymemory_warning(text: &str) -> bool {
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

pub(crate) fn strip_bom(body: &[u8]) -> &[u8] {
    body.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(body)
}

pub(crate) fn unescape_basic(text: &str) -> String {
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
