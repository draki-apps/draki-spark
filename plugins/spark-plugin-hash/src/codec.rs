//! Base64 encode and decode rows.

use spark_plugin_guest::{ResultItem, action_copy};

use super::digest::{decode_base64, decoded_utf8_text, encode_base64, hex_encode};
use super::rows::row_item;

pub fn base64_rows(input: &str) -> Vec<ResultItem> {
    let mut rows = Vec::new();
    if let Some(decoded) = decode_base64(input) {
        if let Some(text) = decoded_utf8_text(&decoded) {
            rows.push(row_item(
                "hash:b64-decode",
                text.clone(),
                "Base64 decode",
                Some("Base64".to_owned()),
                1_700,
                action_copy("copy", text),
            ));
        } else if input.trim_end().ends_with('=') {
            let hex = hex_encode(&decoded);
            let title = format!("{} bytes ({hex})", decoded.len());
            rows.push(row_item(
                "hash:b64-decode",
                title,
                "Base64 decode (hex)",
                Some("Base64".to_owned()),
                1_700,
                action_copy("copy", hex),
            ));
        }
    }
    rows.extend(base64_byte_rows("text", input.as_bytes()));
    rows
}

pub fn base64_byte_rows(label: &str, bytes: &[u8]) -> Vec<ResultItem> {
    let standard = encode_base64(bytes, false);
    let url = encode_base64(bytes, true);
    vec![
        row_item(
            "hash:b64",
            standard.clone(),
            &format!("Base64 · {label}"),
            Some("Base64".to_owned()),
            1_600,
            action_copy("copy", standard),
        ),
        row_item(
            "hash:b64url",
            url.clone(),
            &format!("Base64 URL · {label}"),
            Some("Base64url".to_owned()),
            1_590,
            action_copy("copy", url),
        ),
    ]
}
