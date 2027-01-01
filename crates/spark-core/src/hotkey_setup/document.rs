pub(super) const SPOTLIGHT_HOTKEY_ID: &str = "64";
const DEFAULT_SPOTLIGHT_PARAMETERS: [i64; 3] = [65535, 49, 1_048_576];

pub(super) struct HotkeySnapshot {
    pub(super) spotlight_enabled: bool,
    pub(super) input_source_conflict: bool,
    pub(super) spotlight_parameters: [i64; 3],
}

impl HotkeySnapshot {
    pub(super) fn unknown() -> Self {
        Self {
            spotlight_enabled: false,
            input_source_conflict: false,
            spotlight_parameters: DEFAULT_SPOTLIGHT_PARAMETERS,
        }
    }
}

pub(super) fn parse_hotkey_document(text: &str) -> Option<HotkeySnapshot> {
    let trimmed = text.trim();
    if trimmed.starts_with('{') {
        parse_hotkey_json(trimmed).or_else(|| parse_hotkey_legacy(trimmed))
    } else {
        parse_hotkey_legacy(trimmed)
    }
}

fn parse_hotkey_json(text: &str) -> Option<HotkeySnapshot> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let root = value.get("AppleSymbolicHotKeys").cloned().unwrap_or(value);
    let entries = root.as_object()?;
    let spotlight = entries.get(SPOTLIGHT_HOTKEY_ID).map(parse_record);
    let spotlight_enabled = spotlight
        .as_ref()
        .map(|record| record.enabled)
        .unwrap_or(true);
    let spotlight_parameters = spotlight
        .as_ref()
        .and_then(|record| record.parameters)
        .unwrap_or(DEFAULT_SPOTLIGHT_PARAMETERS);
    let input_source_conflict = ["60", "61"].into_iter().any(|id| {
        entries
            .get(id)
            .map(parse_record)
            .is_some_and(|record| record.enabled && record.parameters.is_some_and(is_cmd_space))
    });
    Some(HotkeySnapshot {
        spotlight_enabled,
        input_source_conflict,
        spotlight_parameters,
    })
}

struct ParsedRecord {
    enabled: bool,
    parameters: Option<[i64; 3]>,
}

fn parse_record(value: &serde_json::Value) -> ParsedRecord {
    let enabled = value.get("enabled").map(parse_flag).unwrap_or(true);
    let parameters = value
        .pointer("/value/parameters")
        .and_then(serde_json::Value::as_array)
        .and_then(|values| {
            let numbers: Vec<i64> = values.iter().filter_map(json_i64).collect();
            (numbers.len() >= 3).then_some([numbers[0], numbers[1], numbers[2]])
        });
    ParsedRecord {
        enabled,
        parameters,
    }
}

fn parse_flag(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(enabled) => *enabled,
        serde_json::Value::Number(number) => number.as_i64().unwrap_or(0) != 0,
        serde_json::Value::String(text) => matches!(text.as_str(), "1" | "true" | "YES" | "yes"),
        _ => false,
    }
}

fn json_i64(value: &serde_json::Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn parse_hotkey_legacy(text: &str) -> Option<HotkeySnapshot> {
    if !text.contains('=') {
        return None;
    }
    let spotlight_body = find_id_dict(text, SPOTLIGHT_HOTKEY_ID);
    let spotlight_enabled = spotlight_body
        .as_deref()
        .and_then(flag_enabled)
        .unwrap_or(true);
    let spotlight_parameters = spotlight_body
        .as_deref()
        .and_then(parse_parameters)
        .unwrap_or(DEFAULT_SPOTLIGHT_PARAMETERS);
    let input_source_conflict = ["60", "61"].into_iter().any(|id| {
        find_id_dict(text, id).is_some_and(|body| {
            flag_enabled(&body).unwrap_or(false)
                && parse_parameters(&body).is_some_and(is_cmd_space)
        })
    });
    Some(HotkeySnapshot {
        spotlight_enabled,
        input_source_conflict,
        spotlight_parameters,
    })
}

fn is_cmd_space(parameters: [i64; 3]) -> bool {
    let [character, keycode, modifiers] = parameters;
    let space = keycode == 49 && matches!(character, 0 | 32 | 65535);
    let command = modifiers & (1 << 20) != 0;
    let other = modifiers & ((1 << 17) | (1 << 18) | (1 << 19)) != 0;
    space && command && !other
}

fn find_id_dict(text: &str, id: &str) -> Option<String> {
    let pattern = format!("{id} =");
    let bytes = text.as_bytes();
    let mut start = 0;
    while let Some(relative) = text[start..].find(&pattern) {
        let index = start + relative;
        let boundary_ok = index == 0 || !bytes[index - 1].is_ascii_digit();
        if boundary_ok {
            let after = text[index + pattern.len()..].trim_start();
            if let Some(body) = capture_braces(after) {
                return Some(body);
            }
        }
        start = index + pattern.len();
    }
    None
}

fn capture_braces(text: &str) -> Option<String> {
    let text = text.trim_start();
    if !text.starts_with('{') {
        return None;
    }
    let mut depth = 0;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(text[..=index].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

fn flag_enabled(body: &str) -> Option<bool> {
    let index = body.find("enabled")?;
    let after = body[index + "enabled".len()..].trim_start();
    let after = after.strip_prefix('=')?.trim_start();
    if after.starts_with('1') || after.starts_with("true") {
        Some(true)
    } else if after.starts_with('0') || after.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn parse_parameters(body: &str) -> Option<[i64; 3]> {
    let start = body.find('(')?;
    let end = start + body[start..].find(')')?;
    let numbers: Vec<i64> = body[start + 1..end]
        .split(|character: char| !character.is_ascii_digit() && character != '-')
        .filter(|token| !token.is_empty())
        .filter_map(|token| token.parse().ok())
        .collect();
    (numbers.len() >= 3).then_some([numbers[0], numbers[1], numbers[2]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_defaults_read_output() {
        let text = r#"
        {
            60 = {
                enabled = 1;
                value = {
                    parameters = (32, 49, 262144);
                    type = standard;
                };
            };
            61 = {
                enabled = 0;
                value = {
                    parameters = (65535, 49, 1048576);
                    type = standard;
                };
            };
            64 = {
                enabled = 0;
                value = {
                    parameters = (65535, 49, 1048576);
                    type = standard;
                };
            };
            164 = {
                enabled = 1;
            };
        }
        "#;
        let snapshot = parse_hotkey_document(text).expect("legacy snapshot");
        assert!(!snapshot.spotlight_enabled);
        assert!(!snapshot.input_source_conflict);
        assert_eq!(snapshot.spotlight_parameters, [65535, 49, 1048576]);
    }

    #[test]
    fn json_detects_disabled_spotlight_and_control_space_is_not_a_conflict() {
        let text = r#"{
            "64": {"enabled": 0, "value": {"parameters": [65535, 49, 1048576]}},
            "60": {"enabled": true, "value": {"parameters": [32, 49, 262144]}},
            "61": {"enabled": "1", "value": {"parameters": ["32", "49", "786432"]}}
        }"#;
        let snapshot = parse_hotkey_document(text).expect("json snapshot");
        assert!(!snapshot.spotlight_enabled);
        assert!(!snapshot.input_source_conflict);
    }
}
