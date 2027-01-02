//! JWT decoding and X.509 summaries.

use anyhow::Context;
use crown::core::Update;
use crown::hash::Hash as DigestHash;
use crown::hash::Sha256;
use crown::x509::{Certificate, GeneralName, PublicKey, SignatureAlgorithm};
use serde_json::Value;

use super::format::{
    blank_to_none, claim_text, colon_hex, expiry_text, format_ip, format_unix, json_i64, jwt_badge,
    pretty_object, serial_hex,
};
use super::scan::{base64url_decode, compact_jwt_candidate, pem_certificate_block};

const MAX_CERT_BYTES: usize = 4 * 1024 * 1024;

/// A locally decoded JSON Web Token. Signature bytes are not verified and are
/// never sent anywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedJwt {
    pub header_json: String,
    pub payload_json: String,
    pub raw_claims: String,
    pub alg: String,
    pub unsigned: bool,
    pub iss: Option<String>,
    pub sub: Option<String>,
    pub aud: Option<String>,
    pub iat: Option<i64>,
    pub iat_text: Option<String>,
    pub nbf: Option<i64>,
    pub nbf_text: Option<String>,
    pub exp: Option<i64>,
    pub exp_text: Option<String>,
    pub expiry: String,
    pub badge: String,
}

/// Parsed X.509 fields used by the certificate preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CertSummary {
    pub subject_cn: Option<String>,
    pub subject_dn: String,
    pub issuer_cn: Option<String>,
    pub issuer_dn: String,
    pub serial_hex: String,
    pub san_dns: Vec<String>,
    pub san_ips: Vec<String>,
    pub sans: Vec<String>,
    pub not_before: i64,
    pub not_after: i64,
    pub not_before_text: String,
    pub not_after_text: String,
    pub days_remaining: i64,
    pub expired: bool,
    pub status: String,
    pub badge: String,
    pub public_key_algorithm: String,
    pub signature_algorithm: String,
    pub fingerprint_sha256: String,
    pub pem: String,
}

pub fn decode_jwt(token: &str, now_secs: i64) -> Option<DecodedJwt> {
    let cleaned = compact_jwt_candidate(token);
    let mut parts = cleaned.split('.');
    let header_b64 = parts.next()?;
    let payload_b64 = parts.next()?;
    let signature_b64 = parts.next()?;
    if parts.next().is_some() || header_b64.is_empty() || payload_b64.is_empty() {
        return None;
    }
    let header_raw = base64url_decode(header_b64)?;
    let payload_raw = base64url_decode(payload_b64)?;
    if !signature_b64.is_empty() {
        base64url_decode(signature_b64)?;
    }
    let header_json = pretty_object(&header_raw)?;
    let payload_json = pretty_object(&payload_raw)?;
    let header: Value = serde_json::from_slice(&header_raw).ok()?;
    let payload: Value = serde_json::from_slice(&payload_raw).ok()?;
    let alg_raw = header
        .get("alg")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let unsigned =
        alg_raw.is_empty() || alg_raw.eq_ignore_ascii_case("none") || signature_b64.is_empty();
    let alg = if alg_raw.is_empty() || alg_raw.eq_ignore_ascii_case("none") {
        "none".to_owned()
    } else {
        alg_raw.to_owned()
    };
    let iss = payload.get("iss").and_then(claim_text);
    let sub = payload.get("sub").and_then(claim_text);
    let aud = payload.get("aud").and_then(claim_text);
    let iat = payload.get("iat").and_then(json_i64);
    let nbf = payload.get("nbf").and_then(json_i64);
    let exp = payload.get("exp").and_then(json_i64);
    let raw_claims = String::from_utf8(payload_raw).ok()?;
    Some(DecodedJwt {
        header_json,
        payload_json,
        raw_claims,
        alg,
        unsigned,
        iss,
        sub,
        aud,
        iat,
        iat_text: iat.map(format_unix),
        nbf,
        nbf_text: nbf.map(format_unix),
        exp,
        exp_text: exp.map(format_unix),
        expiry: expiry_text(exp, nbf, now_secs),
        badge: jwt_badge(unsigned, exp, nbf, now_secs).to_owned(),
    })
}

/// Inspect one PEM or DER X.509 certificate. Files larger than 4 MiB are rejected
/// before parsing so a huge selection cannot be loaded.
pub fn inspect_cert_bytes(bytes: &[u8], now_secs: i64) -> anyhow::Result<CertSummary> {
    if bytes.is_empty() {
        anyhow::bail!("certificate file is empty");
    }
    if bytes.len() > MAX_CERT_BYTES {
        anyhow::bail!("certificate exceeds 4 MiB limit ({} bytes)", bytes.len());
    }
    let certificate = if let Some(pem) = pem_certificate_block(bytes) {
        Certificate::from_pem(pem).context("parse PEM certificate")?
    } else {
        Certificate::parse(bytes).context("parse DER certificate")?
    };
    Ok(summarize_cert(&certificate, now_secs))
}

fn summarize_cert(cert: &Certificate, now_secs: i64) -> CertSummary {
    let validity = cert.validity();
    let not_before = validity.not_before.to_unix();
    let not_after = validity.not_after.to_unix();
    let expired = now_secs > not_after;
    let days_remaining = not_after.saturating_sub(now_secs).div_euclid(86_400);
    let not_yet = now_secs < not_before;
    let (badge, status) = if expired {
        let ago = now_secs.saturating_sub(not_after).div_euclid(86_400).max(0);
        let status = if ago == 0 {
            "Expired".to_owned()
        } else {
            format!("Expired · {ago}d ago")
        };
        ("Expired", status)
    } else if not_yet {
        ("Not yet valid", "Not yet valid".to_owned())
    } else if days_remaining <= 0 {
        ("Valid", "Valid · expires today".to_owned())
    } else {
        ("Valid", format!("Valid · {days_remaining}d remaining"))
    };
    let (san_dns, san_ips, sans) = san_fields(cert);
    let subject = cert.subject();
    let issuer = cert.issuer();
    let der = cert.encode();
    CertSummary {
        subject_cn: blank_to_none(subject.common_name()),
        subject_dn: subject.to_string(),
        issuer_cn: blank_to_none(issuer.common_name()),
        issuer_dn: issuer.to_string(),
        serial_hex: serial_hex(cert.serial_number()),
        san_dns,
        san_ips,
        sans,
        not_before,
        not_after,
        not_before_text: format_unix(not_before),
        not_after_text: format_unix(not_after),
        days_remaining,
        expired,
        status,
        badge: badge.to_owned(),
        public_key_algorithm: public_key_algorithm(cert.public_key()),
        signature_algorithm: signature_algorithm_name(cert),
        fingerprint_sha256: sha256_fingerprint(&der),
        pem: cert.to_pem(),
    }
}

fn san_fields(cert: &Certificate) -> (Vec<String>, Vec<String>, Vec<String>) {
    let Some(names) = cert.tbs().subject_alt_names() else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let mut dns = Vec::new();
    let mut ips = Vec::new();
    let mut labels = Vec::new();
    for name in names {
        match &name {
            GeneralName::DnsName(value) => {
                dns.push(value.clone());
                labels.push(format!("DNS:{value}"));
            }
            GeneralName::IpAddress(bytes) => {
                let ip = format_ip(bytes);
                ips.push(ip.clone());
                labels.push(format!("IP:{ip}"));
            }
            GeneralName::Rfc822Name(value) => labels.push(format!("email:{value}")),
            GeneralName::Uri(value) => labels.push(format!("URI:{value}")),
            GeneralName::DirectoryName(dn) => labels.push(format!("DN:{dn}")),
            _ => {}
        }
    }
    (dns, ips, labels)
}

fn public_key_algorithm(key: &PublicKey) -> String {
    match key {
        PublicKey::Rsa(rsa) => format!("RSA ({}-bit)", rsa.bit_len()),
        PublicKey::Ec(ec) => format!("ECDSA ({})", ec.curve()),
        PublicKey::Ed25519(_) => "Ed25519".to_owned(),
        PublicKey::Ed448(_) => "Ed448".to_owned(),
        PublicKey::X25519(_) => "X25519".to_owned(),
        PublicKey::X448(_) => "X448".to_owned(),
        PublicKey::Sm2(_) => "SM2".to_owned(),
        PublicKey::Unknown { algorithm, .. } => format!("Unknown ({})", algorithm.oid),
        _ => "Unknown".to_owned(),
    }
}

fn signature_algorithm_name(cert: &Certificate) -> String {
    match SignatureAlgorithm::from_identifier(cert.signature_algorithm()) {
        Ok(SignatureAlgorithm::RsaPkcs1v15(hash)) => format!("{} with RSA", digest_name(hash)),
        Ok(SignatureAlgorithm::RsaPss { hash, .. }) => {
            format!("{} with RSA-PSS", digest_name(hash))
        }
        Ok(SignatureAlgorithm::Ecdsa(hash)) => format!("{} with ECDSA", digest_name(hash)),
        Ok(SignatureAlgorithm::Ed25519) => "Ed25519".to_owned(),
        Ok(SignatureAlgorithm::Ed448) => "Ed448".to_owned(),
        Ok(SignatureAlgorithm::Sm2) => "SM2 with SM3".to_owned(),
        Ok(_) | Err(_) => cert.signature_algorithm().oid.to_string(),
    }
}

fn digest_name(hash: crown::x509::Hash) -> String {
    use crown::x509::Hash;
    match hash {
        Hash::Sha1 => "SHA-1",
        Hash::Sha224 => "SHA-224",
        Hash::Sha256 => "SHA-256",
        Hash::Sha384 => "SHA-384",
        Hash::Sha512 => "SHA-512",
        Hash::Sha512_224 => "SHA-512/224",
        Hash::Sha512_256 => "SHA-512/256",
        Hash::Sha3_224 => "SHA3-224",
        Hash::Sha3_256 => "SHA3-256",
        Hash::Sha3_384 => "SHA3-384",
        Hash::Sha3_512 => "SHA3-512",
        Hash::Sm3 => "SM3",
        Hash::Ripemd160 => "RIPEMD-160",
        _ => return format!("{hash:?}"),
    }
    .to_owned()
}

fn sha256_fingerprint(der: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(der);
    colon_hex(&hasher.finalize())
}
