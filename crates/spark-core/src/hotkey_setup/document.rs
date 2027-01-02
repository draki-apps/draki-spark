pub(super) const SPOTLIGHT_HOTKEY_ID: &str = "64";
const DEFAULT_SPOTLIGHT_PARAMETERS: [i64; 3] = [65535, 49, 1_048_576];
const MAX_HOTKEY_DOC_BYTES: usize = 1024 * 1024;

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
    if text.len() > MAX_HOTKEY_DOC_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{') {
        parse_hotkey_json(trimmed).or_else(|| parse_hotkey_legacy(trimmed))
    } else if trimmed.starts_with("<?xml")
        || trimmed.starts_with("<!DOCTYPE")
        || trimmed.starts_with("<plist")
        || trimmed.starts_with("<dict")
    {
        parse_hotkey_xml(trimmed)
    } else {
        parse_hotkey_legacy(trimmed)
    }
}

fn parse_hotkey_json(text: &str) -> Option<HotkeySnapshot> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let root = value.get("AppleSymbolicHotKeys").unwrap_or(&value);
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
            let mut nums = values.iter().filter_map(json_i64);
            Some([nums.next()?, nums.next()?, nums.next()?])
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

fn parse_hotkey_xml(text: &str) -> Option<HotkeySnapshot> {
    if !text.contains("<dict") {
        return None;
    }
    let spotlight_body = find_xml_key_dict(text, SPOTLIGHT_HOTKEY_ID);
    let spotlight_enabled = spotlight_body.and_then(xml_flag_enabled).unwrap_or(true);
    let spotlight_parameters = spotlight_body
        .and_then(xml_parse_parameters)
        .unwrap_or(DEFAULT_SPOTLIGHT_PARAMETERS);
    let input_source_conflict = ["60", "61"].into_iter().any(|id| {
        find_xml_key_dict(text, id).is_some_and(|body| {
            xml_flag_enabled(body).unwrap_or(false)
                && xml_parse_parameters(body).is_some_and(is_cmd_space)
        })
    });
    Some(HotkeySnapshot {
        spotlight_enabled,
        input_source_conflict,
        spotlight_parameters,
    })
}

fn find_xml_key_dict<'a>(text: &'a str, id: &str) -> Option<&'a str> {
    let needle = format!("<key>{id}</key>");
    let start = text.find(&needle)? + needle.len();
    capture_xml_dict(text[start..].trim_start())
}

fn capture_xml_dict(text: &str) -> Option<&str> {
    if !text.starts_with("<dict>") {
        return None;
    }
    let mut depth = 0_usize;
    let mut offset = 0_usize;
    while let Some(rel) = text[offset..].find('<') {
        let idx = offset + rel;
        let tail = &text[idx..];
        if tail.starts_with("<dict>") {
            depth += 1;
            offset = idx + "<dict>".len();
        } else if tail.starts_with("<dict/>") {
            if depth == 0 {
                return Some(&text[..idx + "<dict/>".len()]);
            }
            offset = idx + "<dict/>".len();
        } else if tail.starts_with("</dict>") {
            depth = depth.saturating_sub(1);
            let end = idx + "</dict>".len();
            if depth == 0 {
                return Some(&text[..end]);
            }
            offset = end;
        } else {
            offset = idx + 1;
        }
    }
    None
}

fn xml_flag_enabled(dict_body: &str) -> Option<bool> {
    let key = "<key>enabled</key>";
    let after = dict_body[dict_body.find(key)? + key.len()..].trim_start();
    if after.starts_with("<true/>") {
        Some(true)
    } else if after.starts_with("<false/>") {
        Some(false)
    } else if let Some(rest) = after.strip_prefix("<integer>") {
        let end = rest.find("</integer>")?;
        Some(rest[..end].trim().parse::<i64>().ok()? != 0)
    } else {
        None
    }
}

fn xml_parse_parameters(dict_body: &str) -> Option<[i64; 3]> {
    let key = "<key>parameters</key>";
    let after = &dict_body[dict_body.find(key)? + key.len()..];
    let arr_start = after.find("<array>")? + "<array>".len();
    let arr_end = arr_start + after[arr_start..].find("</array>")?;
    let array_body = &after[arr_start..arr_end];
    let mut nums = Vec::with_capacity(3);
    let mut cursor = 0_usize;
    while let Some(rel) = array_body[cursor..].find("<integer>") {
        let val_start = cursor + rel + "<integer>".len();
        let val_end = val_start + array_body[val_start..].find("</integer>")?;
        if let Ok(n) = array_body[val_start..val_end].trim().parse::<i64>() {
            nums.push(n);
            if nums.len() == 3 {
                return Some([nums[0], nums[1], nums[2]]);
            }
        }
        cursor = val_end + "</integer>".len();
    }
    None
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
    let mut depth = 0_i32;
    for (index, character) in text.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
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
    let mut nums = body[start + 1..end]
        .split(|character: char| !character.is_ascii_digit() && character != '-')
        .filter(|token| !token.is_empty())
        .filter_map(|token| token.parse().ok());
    Some([nums.next()?, nums.next()?, nums.next()?])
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
    fn json_and_xml_plist_detect_disabled_spotlight_and_input_source_conflicts() {
        let text = r#"{
            "64": {"enabled": 0, "value": {"parameters": [65535, 49, 1048576]}},
            "60": {"enabled": true, "value": {"parameters": [32, 49, 262144]}},
            "61": {"enabled": "1", "value": {"parameters": ["32", "49", "786432"]}}
        }"#;
        let snapshot = parse_hotkey_document(text).expect("json snapshot");
        assert!(!snapshot.spotlight_enabled);
        assert!(!snapshot.input_source_conflict);

        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <plist version="1.0"><dict>
            <key>AppleSymbolicHotKeys</key><dict>
                <key>60</key><dict><key>enabled</key><true/><key>value</key><dict><key>parameters</key><array><integer>32</integer><integer>49</integer><integer>1048576</integer></array></dict></dict>
                <key>64</key><dict><key>enabled</key><false/><key>value</key><dict><key>parameters</key><array><integer>65535</integer><integer>49</integer><integer>1048576</integer></array></dict></dict>
            </dict>
        </dict></plist>"#;
        let xml_snap = parse_hotkey_document(xml).expect("xml snapshot");
        assert!(!xml_snap.spotlight_enabled);
        assert!(xml_snap.input_source_conflict);
    }
}
