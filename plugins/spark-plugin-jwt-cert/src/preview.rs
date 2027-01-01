//! Markdown previews for decoded tokens and certificates.

use super::model::{CertSummary, DecodedJwt};

pub fn jwt_preview(decoded: &DecodedJwt) -> String {
    let mut lines = vec!["## JWT".to_owned(), String::new()];
    if decoded.unsigned {
        lines.push("⚠ alg: none".to_owned());
        lines.push(String::new());
    }
    lines.push(format!("**alg:** {}", decoded.alg));
    lines.push(format!("**status:** {}", decoded.badge));
    lines.push(format!("**expiry:** {}", decoded.expiry));
    if let Some(sub) = &decoded.sub {
        lines.push(format!("**sub:** {sub}"));
    }
    if let Some(iss) = &decoded.iss {
        lines.push(format!("**iss:** {iss}"));
    }
    if let Some(aud) = &decoded.aud {
        lines.push(format!("**aud:** {aud}"));
    }
    if let (Some(iat), Some(text)) = (decoded.iat, &decoded.iat_text) {
        lines.push(format!("**iat:** {iat} ({text})"));
    }
    if let (Some(nbf), Some(text)) = (decoded.nbf, &decoded.nbf_text) {
        lines.push(format!("**nbf:** {nbf} ({text})"));
    }
    if let (Some(exp), Some(text)) = (decoded.exp, &decoded.exp_text) {
        lines.push(format!("**exp:** {exp} ({text})"));
    }
    lines.push(String::new());
    lines.push("### Header".to_owned());
    lines.push(String::new());
    lines.push("```json".to_owned());
    lines.push(decoded.header_json.clone());
    lines.push("```".to_owned());
    lines.push(String::new());
    lines.push("### Payload".to_owned());
    lines.push(String::new());
    lines.push("```json".to_owned());
    lines.push(decoded.payload_json.clone());
    lines.push("```".to_owned());
    lines.join("\n")
}

pub fn cert_preview(summary: &CertSummary) -> String {
    let mut lines = vec![
        "## X.509 Certificate".to_owned(),
        String::new(),
        format!("**Subject:** {}", summary.subject_dn),
        format!(
            "**Subject CN:** {}",
            summary.subject_cn.as_deref().unwrap_or("—")
        ),
        format!("**Issuer:** {}", summary.issuer_dn),
        format!(
            "**Issuer CN:** {}",
            summary.issuer_cn.as_deref().unwrap_or("—")
        ),
        format!("**Serial:** {}", summary.serial_hex),
        format!("**Public Key:** {}", summary.public_key_algorithm),
        format!("**Signature:** {}", summary.signature_algorithm),
        format!("**SHA-256:** {}", summary.fingerprint_sha256),
        format!("**Not Before:** {}", summary.not_before_text),
        format!("**Not After:** {}", summary.not_after_text),
        format!("**Status:** {}", summary.status),
        String::new(),
        "### Subject Alternative Names".to_owned(),
        String::new(),
    ];
    if summary.sans.is_empty() {
        lines.push("(none)".to_owned());
    } else {
        for san in &summary.sans {
            lines.push(format!("- {san}"));
        }
    }
    lines.join("\n")
}
