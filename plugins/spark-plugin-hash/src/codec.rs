//! Base64 encode and decode rows.

use spark_plugin_guest::{ResultItem, action_copy};

use super::digest::{decode_base64, encode_base64};
use super::rows::row_item;

pub fn base64_rows(input: &str) -> Vec<ResultItem> {
    if let Some(decoded) = decode_base64(input) {
        let text = String::from_utf8_lossy(&decoded).into_owned();
        let preview = if decoded
            .iter()
            .all(|byte| byte.is_ascii_graphic() || byte.is_ascii_whitespace())
        {
            text
        } else {
            format!("{} bytes", decoded.len())
        };
        vec![row_item(
            "hash:b64-decode",
            preview.clone(),
            "Base64 decode",
            Some("Base64".to_owned()),
            1_700,
            action_copy("copy", preview),
        )]
    } else {
        base64_byte_rows("text", input.as_bytes())
    }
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
