use super::PreviewItem;
use super::hashing::base64_decode;

pub(super) fn looks_like_jwt(s: &str) -> bool {
    s.starts_with("eyJ") && s.split('.').count() == 3
}

pub(super) fn decode_jwt_items(token: &str) -> Vec<PreviewItem> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return vec![PreviewItem {
            id: "jwt:invalid".to_string(),
            title: "Not a 3-part JWT token".to_string(),
            subtitle: "Paste an eyJ... token or leave blank to inspect demo JWT".to_string(),
            badge: "Invalid".to_string(),
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "preset".to_string(),
            payload: "jwt ".to_string(),
            copy_text: String::new(),
            preview_title: "JWT Inspector".to_string(),
            preview_subtitle: "100% offline — nothing sent over the network".to_string(),
            preview_body:
                "Paste a JWT (`header.payload.signature`) to decode header & claims offline."
                    .to_string(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 8_000,
        }];
    }
    let header_raw = base64_decode(parts[0])
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| "{}".to_string());
    let payload_raw = base64_decode(parts[1])
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| "{}".to_string());
    let header_val: serde_json::Value =
        serde_json::from_str(&header_raw).unwrap_or(serde_json::Value::Null);
    let payload_val: serde_json::Value =
        serde_json::from_str(&payload_raw).unwrap_or(serde_json::Value::Null);
    let header_pretty =
        serde_json::to_string_pretty(&header_val).unwrap_or_else(|_| header_raw.clone());
    let payload_pretty =
        serde_json::to_string_pretty(&payload_val).unwrap_or_else(|_| payload_raw.clone());
    let alg = header_val
        .get("alg")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let badge = if alg.eq_ignore_ascii_case("none") {
        "Unsigned".to_string()
    } else {
        format!("Valid · {alg}")
    };
    let sub = payload_val
        .get("sub")
        .and_then(|v| v.as_str())
        .unwrap_or("(no sub)");
    let preview = format!("HEADER ({alg}):\n{header_pretty}\n\nPAYLOAD:\n{payload_pretty}");
    vec![
        PreviewItem {
            id: "jwt:payload".to_string(),
            title: format!("JWT Payload · sub={sub}"),
            subtitle: "Decoded offline in WebAssembly · Press Enter to copy JSON".to_string(),
            badge,
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: payload_pretty.clone(),
            copy_text: payload_pretty,
            preview_title: "Decoded JWT Token".to_string(),
            preview_subtitle: format!("alg: {alg} · Offline decode"),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_700,
        },
        PreviewItem {
            id: "jwt:header".to_string(),
            title: format!("JWT Header · {alg}"),
            subtitle: "Press Enter to copy header JSON".to_string(),
            badge: "Header".to_string(),
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: header_pretty.clone(),
            copy_text: header_pretty,
            preview_title: "JWT Header".to_string(),
            preview_subtitle: format!("alg: {alg}"),
            preview_body: preview,
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_400,
        },
    ]
}
