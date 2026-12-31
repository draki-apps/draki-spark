//! JWT decoder and X.509 certificate inspector.
//!
//! Tokens and certificates stay on device. This plugin never opens a network
//! connection and never forwards them anywhere.

#![cfg_attr(not(test), allow(dead_code))]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use crown::core::Update;
use crown::hash::Hash as DigestHash;
use crown::hash::Sha256;
use crown::pki::asn1::Asn1Time;
use crown::x509::{Certificate, GeneralName, PublicKey, SignatureAlgorithm};
use serde_json::Value;
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "jwt-cert",
    name: "JWT & Certificates",
    description: "Decode JWT tokens and inspect X.509 certificates",
    trigger: "jwt",
    icon_key: "key",
    accent_hex: "#8B5CF6",
    category: "Developer",
    placeholder: "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
    debounce_ms: 20,
};

const MAX_CERT_BYTES: usize = 4 * 1024 * 1024;
const PEM_BEGIN: &str = "-----BEGIN CERTIFICATE-----";
const PEM_BEGIN_X509: &str = "-----BEGIN X509 CERTIFICATE-----";
const PEM_END: &str = "-----END CERTIFICATE-----";
const PEM_END_X509: &str = "-----END X509 CERTIFICATE-----";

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

struct PluginState {
    active_dir: Mutex<Option<PathBuf>>,
    selected_files: Mutex<Vec<PathBuf>>,
}

/// JWT and X.509 plugin. Selection is pushed by the host context provider.
#[derive(Clone)]
pub struct JwtCertPlugin {
    state: Arc<PluginState>,
}

impl Default for JwtCertPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl JwtCertPlugin {
    pub fn new() -> Self {
        Self {
            state: Arc::new(PluginState {
                active_dir: Mutex::new(None),
                selected_files: Mutex::new(Vec::new()),
            }),
        }
    }

    pub fn set_active_context(&self, active_dir: Option<PathBuf>, selected_files: Vec<PathBuf>) {
        *util::lock(&self.state.active_dir) = active_dir;
        *util::lock(&self.state.selected_files) = selected_files;
    }

    /// Untriggered routing for a pasted JWT, a PEM block, or a cert keyword
    /// paired with a selected certificate or an explicit certificate path.
    pub fn matches_global_query(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return false;
        }
        if find_jwt(query).is_some() || contains_pem_certificate(query) {
            return true;
        }
        has_cert_keyword(query) && (self.has_selected_cert() || mentions_cert_path(query))
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let trigger = util::normalized_trigger(ctx);
        let triggered = trigger.is_some_and(|value| value.eq_ignore_ascii_case(META.trigger));
        if trigger.is_some() && !triggered {
            return Vec::new();
        }
        let text = util::search_text(ctx).trim();
        if !triggered && !self.matches_global_query(text) {
            return Vec::new();
        }
        util::finalize(self.items_for(text, triggered), ctx.limit)
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match action_id {
            "hint" => Ok(util::outcome(
                "Paste a JWT or choose a .pem/.crt/.cer/.der file",
                false,
            )),
            "copy" => Ok(PluginActionOutcome {
                close_launcher: false,
                toast: Some("Copied".to_owned()),
                copy_text: Some(payload.to_owned()),
                ..PluginActionOutcome::default()
            }),
            other => anyhow::bail!("unsupported jwt-cert action `{other}`"),
        }
    }

    fn has_selected_cert(&self) -> bool {
        util::lock(&self.state.selected_files)
            .iter()
            .any(|path| is_cert_path(path))
    }

    fn items_for(&self, text: &str, triggered: bool) -> Vec<SearchItem> {
        let now = now_secs();
        if contains_pem_certificate(text) {
            return match inspect_cert_bytes(text.as_bytes(), now) {
                Ok(summary) => vec![cert_item(&summary, None, 0)],
                Err(err) => vec![hint(
                    "jwt-cert:cert:error",
                    "Unable to inspect certificate",
                    &err.to_string(),
                )],
            };
        }
        if let Some(token) = find_jwt(text) {
            return match decode_jwt(token, now) {
                Some(decoded) => jwt_items(&decoded),
                None => vec![hint(
                    "jwt-cert:jwt:error",
                    "Unable to decode JWT",
                    "The token is not a valid header.payload.signature",
                )],
            };
        }
        let paths = self.cert_paths(text, triggered);
        if paths.is_empty() {
            if triggered {
                return vec![hint(
                    "jwt-cert:hint",
                    "Paste a JWT or a certificate",
                    META.placeholder,
                )];
            }
            return Vec::new();
        }
        paths
            .into_iter()
            .enumerate()
            .map(|(index, path)| match read_and_inspect(&path, now) {
                Ok(summary) => cert_item(&summary, Some(&path), index),
                Err(err) => hint(
                    &format!("jwt-cert:cert:error:{index}"),
                    "Unable to inspect certificate",
                    &format!("{}: {err}", path.display()),
                ),
            })
            .collect()
    }

    fn cert_paths(&self, text: &str, triggered: bool) -> Vec<PathBuf> {
        let active_dir = util::lock(&self.state.active_dir).clone();
        let mut paths = explicit_cert_paths(text, active_dir.as_deref());
        if paths.is_empty() && (triggered || has_cert_keyword(text)) {
            let selected = util::lock(&self.state.selected_files).clone();
            for path in selected {
                if is_cert_path(&path) && !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
        paths
    }
}

impl BuiltinPlugin for JwtCertPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

/// Decode a compact JWT. Returns `None` when the token is not three base64url
/// segments whose header and payload are JSON objects.
pub fn decode_jwt(token: &str, now_secs: i64) -> Option<DecodedJwt> {
    let token = trim_token(token.trim());
    let token = token
        .strip_prefix("Bearer ")
        .or_else(|| token.strip_prefix("bearer "))
        .unwrap_or(token)
        .trim();
    let mut parts = token.split('.');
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
    let unsigned = alg_raw.is_empty() || alg_raw.eq_ignore_ascii_case("none");
    let alg = if unsigned {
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
        expiry: expiry_text(exp, now_secs),
        badge: jwt_badge(unsigned, exp, now_secs).to_owned(),
    })
}

/// Inspect one PEM or DER X.509 certificate. Files larger than 4 MiB are rejected
/// before parsing so a huge selection cannot be loaded.
pub fn inspect_cert_bytes(bytes: &[u8], now_secs: i64) -> anyhow::Result<CertSummary> {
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
    let days_remaining = (not_after - now_secs).div_euclid(86_400);
    let not_yet = now_secs < not_before;
    let (badge, status) = if now_secs > not_after {
        let ago = (now_secs - not_after).div_euclid(86_400).max(0);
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

fn read_and_inspect(path: &Path, now_secs: i64) -> anyhow::Result<CertSummary> {
    let meta = fs::metadata(path).with_context(|| format!("read {}", path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("not a file");
    }
    if meta.len() > MAX_CERT_BYTES as u64 {
        anyhow::bail!("certificate exceeds 4 MiB limit");
    }
    let bytes = fs::read(path).with_context(|| format!("read {}", path.display()))?;
    inspect_cert_bytes(&bytes, now_secs)
}

fn jwt_items(decoded: &DecodedJwt) -> Vec<SearchItem> {
    let mut items = vec![jwt_summary(decoded)];
    if let Some(sub) = &decoded.sub {
        items.push(claim_row("sub", sub, sub.clone(), 1_900));
    }
    if let Some(iss) = &decoded.iss {
        items.push(claim_row("iss", iss, iss.clone(), 1_800));
    }
    if let Some(exp) = decoded.exp {
        let title = decoded.exp_text.clone().unwrap_or_else(|| exp.to_string());
        items.push(claim_row("exp", &title, exp.to_string(), 1_700));
    }
    if let Some(aud) = &decoded.aud {
        items.push(claim_row("aud", aud, aud.clone(), 1_600));
    }
    items
}

fn jwt_summary(decoded: &DecodedJwt) -> SearchItem {
    let title = if decoded.unsigned {
        "⚠ alg: none".to_owned()
    } else if let Some(sub) = &decoded.sub {
        format!("JWT · {sub}")
    } else {
        "JWT".to_owned()
    };
    let subtitle = if decoded.unsigned {
        format!("⚠ alg: none · {}", decoded.expiry)
    } else {
        format!("{} · alg {}", decoded.expiry, decoded.alg)
    };
    util::draft_item(ItemDraft {
        id: "jwt-cert:jwt:summary".to_owned(),
        title,
        subtitle,
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: Some(jwt_preview(decoded)),
        badge: Some(decoded.badge.clone()),
        score: 2_000,
        primary: ItemAction::CopyText {
            text: decoded.payload_json.clone(),
        },
        secondary: vec![
            util::named(
                "copy-header",
                "Copy Header JSON",
                "",
                ItemAction::CopyText {
                    text: decoded.header_json.clone(),
                },
            ),
            util::named(
                "copy-claims",
                "Copy Raw Claims",
                "",
                ItemAction::CopyText {
                    text: decoded.raw_claims.clone(),
                },
            ),
        ],
    })
}

fn jwt_preview(decoded: &DecodedJwt) -> String {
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

fn claim_row(key: &str, title: &str, copy: String, score: i64) -> SearchItem {
    let subtitle = if key == "exp" {
        format!("exp · {copy}")
    } else {
        key.to_owned()
    };
    util::draft_item(ItemDraft {
        id: format!("jwt-cert:claim:{key}"),
        title: title.to_owned(),
        subtitle,
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: Some(key.to_owned()),
        score,
        primary: ItemAction::CopyText { text: copy },
        secondary: Vec::new(),
    })
}

fn cert_item(summary: &CertSummary, path: Option<&Path>, index: usize) -> SearchItem {
    let title = summary
        .subject_cn
        .clone()
        .filter(|cn| !cn.is_empty())
        .unwrap_or_else(|| summary.subject_dn.clone());
    let path_text = path.map(|path| path.display().to_string());
    util::draft_item(ItemDraft {
        id: format!("jwt-cert:cert:{index}:{}", summary.fingerprint_sha256),
        title,
        subtitle: format!("{} · {}", summary.status, summary.fingerprint_sha256),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: path_text,
        preview_text: Some(cert_preview(summary)),
        badge: Some(summary.badge.clone()),
        score: 2_000 - index as i64,
        primary: ItemAction::CopyText {
            text: summary.fingerprint_sha256.clone(),
        },
        secondary: vec![
            util::named(
                "copy-subject",
                "Copy Subject/SANs",
                "",
                ItemAction::CopyText {
                    text: subject_sans_text(summary),
                },
            ),
            util::named(
                "copy-pem",
                "Copy PEM info",
                "",
                ItemAction::CopyText {
                    text: summary.pem.clone(),
                },
            ),
        ],
    })
}

fn cert_preview(summary: &CertSummary) -> String {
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

fn subject_sans_text(summary: &CertSummary) -> String {
    let mut lines = vec![
        format!("Subject: {}", summary.subject_dn),
        format!(
            "Subject CN: {}",
            summary.subject_cn.as_deref().unwrap_or("")
        ),
        format!("Issuer: {}", summary.issuer_dn),
    ];
    if summary.sans.is_empty() {
        lines.push("SANs: (none)".to_owned());
    } else {
        lines.push(format!("SANs: {}", summary.sans.join(", ")));
    }
    lines.join("\n")
}

fn hint(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(subtitle, 180),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: "hint".to_owned(),
            payload: String::new(),
        },
        secondary: Vec::new(),
    })
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn format_unix(timestamp: i64) -> String {
    let time = Asn1Time::from_unix(timestamp, true);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

fn expiry_text(exp: Option<i64>, now_secs: i64) -> String {
    let Some(exp) = exp else {
        return "No expiry".to_owned();
    };
    if now_secs >= exp {
        let delta = now_secs - exp;
        if delta == 0 {
            "Expired just now".to_owned()
        } else {
            format!("Expired {} ago", format_span(delta))
        }
    } else {
        format!("Expires in {}", format_span(exp - now_secs))
    }
}

fn format_span(total_secs: i64) -> String {
    let total = total_secs.max(0);
    let days = total / 86_400;
    let hours = (total % 86_400) / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{hours}h {minutes}m")
        } else {
            format!("{hours}h")
        }
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{seconds}s")
    }
}

fn jwt_badge(unsigned: bool, exp: Option<i64>, now_secs: i64) -> &'static str {
    if unsigned {
        "Unsigned"
    } else if exp.is_some_and(|exp| now_secs >= exp) {
        "Expired"
    } else {
        "Valid"
    }
}

fn pretty_object(bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if !value.is_object() {
        return None;
    }
    serde_json::to_string_pretty(&value).ok()
}

fn claim_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Bool(flag) => Some(flag.to_string()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => {
            if items.is_empty() {
                return None;
            }
            if items.iter().all(Value::is_string) {
                Some(
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            } else {
                Some(value.to_string())
            }
        }
        Value::Object(_) => Some(value.to_string()),
    }
}

fn json_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().and_then(|number| i64::try_from(number).ok()))
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

fn serial_hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "00".to_owned();
    }
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02X}"));
    }
    out
}

fn colon_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len().saturating_mul(3));
    for (index, byte) in bytes.iter().enumerate() {
        if index > 0 {
            out.push(':');
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn format_ip(bytes: &[u8]) -> String {
    match bytes {
        [a, b, c, d] => format!("{a}.{b}.{c}.{d}"),
        bytes if bytes.len() == 16 => {
            let Ok(octets) = <[u8; 16]>::try_from(bytes) else {
                return serial_hex(bytes);
            };
            std::net::Ipv6Addr::from(octets).to_string()
        }
        other => serial_hex(other),
    }
}

fn contains_pem_certificate(text: &str) -> bool {
    text.contains(PEM_BEGIN) || text.contains(PEM_BEGIN_X509)
}

fn pem_certificate_block(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    if !contains_pem_certificate(text) {
        return None;
    }
    let (start, end_marker) = if let Some(start) = text.find(PEM_BEGIN) {
        (start, PEM_END)
    } else {
        let start = text.find(PEM_BEGIN_X509)?;
        (start, PEM_END_X509)
    };
    let end_rel = text[start..].find(end_marker)?;
    let end = start + end_rel + end_marker.len();
    Some(&text[start..end])
}

fn find_jwt(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if looks_like_jwt(trimmed) {
        return Some(trim_token(trimmed));
    }
    text.split_whitespace()
        .find(|token| looks_like_jwt(token))
        .map(trim_token)
}

fn looks_like_jwt(token: &str) -> bool {
    let token = trim_token(token);
    let token = token
        .strip_prefix("Bearer ")
        .or_else(|| token.strip_prefix("bearer "))
        .unwrap_or(token)
        .trim();
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if parts.next().is_some()
        || !header.starts_with("eyJ")
        || header.is_empty()
        || payload.is_empty()
    {
        return false;
    }
    let Ok(header_raw) = base64url_decode(header).ok_or(()) else {
        return false;
    };
    if base64url_decode(payload).is_none() {
        return false;
    }
    if !signature.is_empty() && base64url_decode(signature).is_none() {
        return false;
    }
    serde_json::from_slice::<Value>(&header_raw)
        .ok()
        .is_some_and(|value| value.is_object())
}

fn has_cert_keyword(query: &str) -> bool {
    if query.contains("证书") || query.contains("校验证书") {
        return true;
    }
    let lower = query.to_ascii_lowercase();
    if lower.contains("x509") || lower.contains("x.509") {
        return true;
    }
    lower
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|word| matches!(word, "cert" | "certs" | "certificate" | "jwt"))
}

fn mentions_cert_path(query: &str) -> bool {
    query
        .split_whitespace()
        .any(|token| path_token(token).is_some())
}

fn explicit_cert_paths(text: &str, active_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for token in text.split_whitespace() {
        let Some(raw) = path_token(token) else {
            continue;
        };
        let resolved = resolve_path(active_dir, raw);
        if !paths.contains(&resolved) {
            paths.push(resolved);
        }
    }
    paths
}

fn path_token(token: &str) -> Option<&str> {
    let token = trim_token(token);
    let token = token
        .rsplit_once('=')
        .map(|(_, rhs)| trim_token(rhs))
        .unwrap_or(token);
    if is_cert_name(token) {
        Some(token)
    } else {
        None
    }
}

fn is_cert_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "pem" | "crt" | "cer" | "der"
            )
        })
}

fn is_cert_path(path: &Path) -> bool {
    is_cert_name(&path.to_string_lossy())
}

fn resolve_path(active_dir: Option<&Path>, token: &str) -> PathBuf {
    let expanded = if token == "~" {
        dirs::home_dir().unwrap_or_else(|| PathBuf::from(token))
    } else if let Some(rest) = token.strip_prefix("~/") {
        dirs::home_dir()
            .map(|home| home.join(rest))
            .unwrap_or_else(|| PathBuf::from(token))
    } else {
        PathBuf::from(token)
    };
    if expanded.is_absolute() {
        return expanded;
    }
    match active_dir {
        Some(dir) => dir.join(expanded),
        None => expanded,
    }
}

fn trim_token(token: &str) -> &str {
    token.trim().trim_matches(|ch: char| {
        matches!(
            ch,
            '"' | '\'' | ',' | ';' | '(' | ')' | '<' | '>' | '[' | ']'
        )
    })
}

fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    let bytes = input.as_bytes();
    let mut pad_from = bytes.len();
    for (index, byte) in bytes.iter().copied().enumerate() {
        if byte == b'=' {
            pad_from = index;
            break;
        }
        b64_value(byte)?;
    }
    if bytes[pad_from..].iter().any(|byte| *byte != b'=') {
        return None;
    }
    let pad_chars = bytes.len() - pad_from;
    if pad_chars > 2 || (pad_chars > 0 && !bytes.len().is_multiple_of(4)) {
        return None;
    }
    let data = &bytes[..pad_from];
    if data.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let mut index = 0;
    while index + 4 <= data.len() {
        let n0 = b64_value(data[index])?;
        let n1 = b64_value(data[index + 1])?;
        let n2 = b64_value(data[index + 2])?;
        let n3 = b64_value(data[index + 3])?;
        out.push((n0 << 2) | (n1 >> 4));
        out.push((n1 << 4) | (n2 >> 2));
        out.push((n2 << 6) | n3);
        index += 4;
    }
    match data.len() - index {
        0 => {}
        2 => {
            let n0 = b64_value(data[index])?;
            let n1 = b64_value(data[index + 1])?;
            out.push((n0 << 2) | (n1 >> 4));
        }
        3 => {
            let n0 = b64_value(data[index])?;
            let n1 = b64_value(data[index + 1])?;
            let n2 = b64_value(data[index + 2])?;
            out.push((n0 << 2) | (n1 >> 4));
            out.push((n1 << 4) | (n2 >> 2));
        }
        _ => return None,
    }
    Some(out)
}

fn b64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crown::x509::{
        CertificateBuilder, Name, PrivateKeyInfo, SignatureAlgorithm, SubjectPublicKeyInfo,
    };
    use spark_core::ItemAction;

    const HS256_TOKEN: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";

    fn global(raw: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: raw.to_owned(),
            trigger: None,
            terms: raw.to_owned(),
            limit: 20,
        }
    }

    fn triggered(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "jwt".to_owned()
            } else {
                format!("jwt {terms}")
            },
            trigger: Some("jwt".to_owned()),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    fn b64url(data: &[u8]) -> String {
        const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        let mut index = 0;
        while index + 3 <= data.len() {
            let n = ((data[index] as u32) << 16)
                | ((data[index + 1] as u32) << 8)
                | data[index + 2] as u32;
            out.push(ALPHA[((n >> 18) & 63) as usize] as char);
            out.push(ALPHA[((n >> 12) & 63) as usize] as char);
            out.push(ALPHA[((n >> 6) & 63) as usize] as char);
            out.push(ALPHA[(n & 63) as usize] as char);
            index += 3;
        }
        let rest = &data[index..];
        if rest.len() == 1 {
            let n = (rest[0] as u32) << 16;
            out.push(ALPHA[((n >> 18) & 63) as usize] as char);
            out.push(ALPHA[((n >> 12) & 63) as usize] as char);
        } else if rest.len() == 2 {
            let n = ((rest[0] as u32) << 16) | ((rest[1] as u32) << 8);
            out.push(ALPHA[((n >> 18) & 63) as usize] as char);
            out.push(ALPHA[((n >> 12) & 63) as usize] as char);
            out.push(ALPHA[((n >> 6) & 63) as usize] as char);
        }
        out
    }

    fn compact_jwt(header: &str, payload: &str, signature: &str) -> String {
        format!(
            "{}.{}.{}",
            b64url(header.as_bytes()),
            b64url(payload.as_bytes()),
            signature
        )
    }

    fn copy_text(action: &ItemAction) -> &str {
        match action {
            ItemAction::CopyText { text } => text,
            other => panic!("expected copy action, got {other:?}"),
        }
    }

    struct SeqRng(u8);

    impl crown::rng::CryptoRng for SeqRng {
        fn try_fill_bytes(&mut self, out: &mut [u8]) -> crown::error::CryptoResult<()> {
            for byte in out {
                *byte = self.0;
                self.0 = self.0.wrapping_add(1);
            }
            Ok(())
        }
    }

    fn ed25519_pkcs8(seed: &[u8; 32]) -> Vec<u8> {
        let mut body = vec![
            0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 32,
        ];
        body.extend_from_slice(seed);
        let mut der = vec![0x30, body.len() as u8];
        der.extend_from_slice(&body);
        der
    }

    fn sample_cert() -> crown::x509::Certificate {
        let info = PrivateKeyInfo::parse(&ed25519_pkcs8(&[0x11; 32])).expect("pkcs8");
        let key = info.decode().expect("ed25519 key");
        let public = key.public_key().expect("public key");
        let spki = SubjectPublicKeyInfo::from_public_key(&public).expect("spki");
        let subject = Name::from_common_name("leaf.spark.example");
        let issuer = Name::from_common_name("ca.spark.example");
        let dns = vec![
            "leaf.spark.example".to_owned(),
            "www.spark.example".to_owned(),
        ];
        CertificateBuilder::new(subject, spki, SignatureAlgorithm::Ed25519)
            .issuer(issuer)
            .serial(vec![0x0a, 0x1b])
            .validity(
                Asn1Time::from_unix(1_700_000_000, true),
                Asn1Time::from_unix(1_900_000_000, true),
            )
            .extension(crown::x509::extensions::subject_alt_name(
                &dns,
                &[[127, 0, 0, 1]],
            ))
            .sign(&key, &mut SeqRng(7))
            .expect("sign cert")
    }

    #[test]
    fn plugin_metadata_matches_contract() {
        assert_eq!(META.id, "jwt-cert");
        assert_eq!(META.name, "JWT & Certificates");
        assert_eq!(
            META.description,
            "Decode JWT tokens and inspect X.509 certificates"
        );
        assert_eq!(META.trigger, "jwt");
        assert_eq!(META.icon_key, "key");
        assert_eq!(META.accent_hex, "#8B5CF6");
        assert_eq!(META.category, "Developer");
        assert_eq!(
            META.placeholder,
            "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file"
        );
        assert_eq!(META.debounce_ms, 20);
    }

    #[test]
    fn decodes_hs256_and_formats_iat_without_expiry() {
        let decoded = decode_jwt(HS256_TOKEN, 1_516_239_022).expect("hs256");
        assert_eq!(decoded.alg, "HS256");
        assert!(!decoded.unsigned);
        assert_eq!(decoded.badge, "Valid");
        assert_eq!(decoded.expiry, "No expiry");
        assert_eq!(decoded.sub.as_deref(), Some("1234567890"));
        assert_eq!(decoded.iat, Some(1_516_239_022));
        assert_eq!(decoded.iat_text.as_deref(), Some("2018-01-18 01:30:22 UTC"));
        assert_eq!(
            decoded.raw_claims,
            r#"{"sub":"1234567890","name":"John Doe","iat":1516239022}"#
        );
        assert!(decoded.header_json.contains("\"alg\": \"HS256\""));
        assert!(decoded.payload_json.contains("\"name\": \"John Doe\""));
        let preview = jwt_preview(&decoded);
        assert!(preview.contains("### Header"));
        assert!(preview.contains("### Payload"));
        assert!(preview.contains("2018-01-18 01:30:22 UTC"));
        assert!(!preview.contains("⚠ alg: none"));
    }

    #[test]
    fn decodes_rs256_and_valid_expiry_countdown() {
        let now = 1_700_000_000;
        let exp = now + 3 * 86_400 + 4 * 3_600;
        let token = compact_jwt(
            r#"{"alg":"RS256","typ":"JWT"}"#,
            &format!(
                r#"{{"sub":"user-1","iss":"https://spark.local","aud":["api","web"],"iat":{now},"exp":{exp}}}"#
            ),
            "sig",
        );
        let decoded = decode_jwt(&token, now).expect("rs256");
        assert_eq!(decoded.alg, "RS256");
        assert_eq!(decoded.badge, "Valid");
        assert_eq!(decoded.expiry, "Expires in 3d 4h");
        assert_eq!(decoded.sub.as_deref(), Some("user-1"));
        assert_eq!(decoded.iss.as_deref(), Some("https://spark.local"));
        assert_eq!(decoded.aud.as_deref(), Some("api, web"));
        let expected_exp = format_unix(exp);
        assert_eq!(decoded.exp_text.as_deref(), Some(expected_exp.as_str()));
        assert!(!decoded.payload_json.contains("\"alg\""));
        assert!(decoded.header_json.contains("RS256"));
    }

    #[test]
    fn expired_jwt_reports_elapsed_time() {
        let now = 1_800_000_000;
        let exp = now - (2 * 3_600 + 15 * 60);
        let token = compact_jwt(
            r#"{"alg":"HS256","typ":"JWT"}"#,
            &format!(r#"{{"sub":"past","exp":{exp}}}"#),
            "sig",
        );
        let decoded = decode_jwt(&token, now).expect("expired");
        assert_eq!(decoded.badge, "Expired");
        assert_eq!(decoded.expiry, "Expired 2h 15m ago");
        assert_eq!(decoded.exp, Some(exp));
    }

    #[test]
    fn alg_none_is_unsigned_even_when_expired() {
        let token = compact_jwt(
            r#"{"alg":"none","typ":"JWT"}"#,
            r#"{"sub":"not-signed","exp":1}"#,
            "",
        );
        let decoded = decode_jwt(&token, 1_700_000_000).expect("none");
        assert!(decoded.unsigned);
        assert_eq!(decoded.alg, "none");
        assert_eq!(decoded.badge, "Unsigned");
        assert!(decoded.expiry.starts_with("Expired "));
        let item = jwt_summary(&decoded);
        assert_eq!(item.title, "⚠ alg: none");
        assert_eq!(item.badge.as_deref(), Some("Unsigned"));
        let preview = item.preview_text.expect("preview");
        assert!(preview.contains("⚠ alg: none"));
        assert_eq!(copy_text(&item.primary_action), decoded.payload_json);
    }

    #[test]
    fn padded_base64url_matches_unpadded_token() {
        let mut parts = HS256_TOKEN.split('.');
        let header = parts.next().unwrap();
        let payload = parts.next().unwrap();
        let signature = parts.next().unwrap();
        assert_eq!(payload.len() % 4, 2);
        let padded = format!("{header}.{payload}==.{signature}");
        let plain = decode_jwt(HS256_TOKEN, 0).unwrap();
        let with_pad = decode_jwt(&padded, 0).unwrap();
        assert_eq!(plain.raw_claims, with_pad.raw_claims);
        assert_eq!(plain.header_json, with_pad.header_json);
        assert_eq!(plain.payload_json, with_pad.payload_json);
    }

    #[test]
    fn rejects_malformed_non_jwt_strings() {
        for sample in [
            "a.b.c",
            "hello world",
            "eyJ.not-json.sig",
            "only-two.parts",
            "",
        ] {
            assert!(decode_jwt(sample, 0).is_none(), "{sample}");
        }
        let header = b64url(br#"{"alg":"HS256"}"#);
        let payload = b64url(b"[]");
        let token = format!("{header}.{payload}.sig");
        assert!(decode_jwt(&token, 0).is_none());
        assert!(JwtCertPlugin::new().matches_global_query(&token));
    }

    #[test]
    fn jwt_rows_copy_payload_header_claims_and_individual_fields() {
        let now = 1_700_000_000;
        let exp = now + 3 * 86_400 + 4 * 3_600;
        let raw = format!(
            r#"{{"sub":"user-1","iss":"https://spark.local","aud":"api","iat":{now},"exp":{exp}}}"#
        );
        let token = compact_jwt(r#"{"alg":"HS256","typ":"JWT"}"#, &raw, "sig");
        let decoded = decode_jwt(&token, now).unwrap();
        let items = jwt_items(&decoded);
        assert_eq!(items[0].id, "jwt-cert:jwt:summary");
        assert_eq!(copy_text(&items[0].primary_action), decoded.payload_json);
        assert_eq!(items[0].secondary_actions[0].label, "Copy Header JSON");
        assert_eq!(
            copy_text(&items[0].secondary_actions[0].action),
            decoded.header_json
        );
        assert_eq!(items[0].secondary_actions[1].label, "Copy Raw Claims");
        assert_eq!(copy_text(&items[0].secondary_actions[1].action), raw);
        let sub = items
            .iter()
            .find(|item| item.id == "jwt-cert:claim:sub")
            .unwrap();
        let iss = items
            .iter()
            .find(|item| item.id == "jwt-cert:claim:iss")
            .unwrap();
        let exp_row = items
            .iter()
            .find(|item| item.id == "jwt-cert:claim:exp")
            .unwrap();
        let aud = items
            .iter()
            .find(|item| item.id == "jwt-cert:claim:aud")
            .unwrap();
        assert_eq!(copy_text(&sub.primary_action), "user-1");
        assert_eq!(copy_text(&iss.primary_action), "https://spark.local");
        assert_eq!(copy_text(&aud.primary_action), "api");
        assert_eq!(copy_text(&exp_row.primary_action), exp.to_string());
        assert_eq!(exp_row.title, format_unix(exp));
    }

    #[test]
    fn pem_and_der_inspection_reports_identity_sans_and_fingerprint() {
        let cert = sample_cert();
        let der = cert.encode();
        let pem = cert.to_pem();
        let now = 1_800_000_000_i64;
        let from_der = inspect_cert_bytes(&der, now).expect("der");
        let from_pem = inspect_cert_bytes(pem.as_bytes(), now).expect("pem");
        let wrapped = format!("notes before the cert\n{pem}\n");
        let from_wrapped = inspect_cert_bytes(wrapped.as_bytes(), now).expect("wrapped");
        for summary in [&from_der, &from_pem, &from_wrapped] {
            assert_eq!(summary.subject_cn.as_deref(), Some("leaf.spark.example"));
            assert_eq!(summary.subject_dn, "CN=leaf.spark.example");
            assert_eq!(summary.issuer_cn.as_deref(), Some("ca.spark.example"));
            assert_eq!(summary.issuer_dn, "CN=ca.spark.example");
            assert_eq!(summary.serial_hex, "0A1B");
            assert_eq!(
                summary.san_dns,
                vec![
                    "leaf.spark.example".to_owned(),
                    "www.spark.example".to_owned()
                ]
            );
            assert_eq!(summary.san_ips, vec!["127.0.0.1".to_owned()]);
            assert_eq!(
                summary.sans,
                vec![
                    "DNS:leaf.spark.example".to_owned(),
                    "DNS:www.spark.example".to_owned(),
                    "IP:127.0.0.1".to_owned()
                ]
            );
            assert_eq!(summary.public_key_algorithm, "Ed25519");
            assert_eq!(summary.signature_algorithm, "Ed25519");
            assert!(!summary.expired);
            assert_eq!(summary.badge, "Valid");
            assert_eq!(summary.days_remaining, (1_900_000_000 - now) / 86_400);
            assert!(summary.status.contains("remaining"));
            assert!(summary.pem.contains(PEM_BEGIN));
        }
        let expected = cert
            .fingerprint(crown::x509::Hash::Sha256)
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        assert_eq!(from_der.fingerprint_sha256, expected);
        assert_eq!(from_pem.fingerprint_sha256, expected);
        assert_eq!(expected.len(), 95);
        assert_eq!(from_der.not_before_text, "2023-11-14 22:13:20 UTC");
        assert_eq!(from_der.not_after_text, "2030-03-17 17:46:40 UTC");

        let expired_at = 1_900_000_000 + 86_400;
        let expired = inspect_cert_bytes(&der, expired_at).unwrap();
        assert!(expired.expired);
        assert_eq!(expired.badge, "Expired");
        assert!(expired.status.contains("ago"));

        let item = cert_item(&from_der, None, 0);
        assert_eq!(copy_text(&item.primary_action), expected);
        assert_eq!(item.secondary_actions[0].label, "Copy Subject/SANs");
        assert_eq!(item.secondary_actions[1].label, "Copy PEM info");
        let subject = copy_text(&item.secondary_actions[0].action);
        assert!(subject.contains("CN=leaf.spark.example"));
        assert!(subject.contains("DNS:www.spark.example"));
        assert!(copy_text(&item.secondary_actions[1].action).contains(PEM_BEGIN));
        let preview = item.preview_text.unwrap();
        assert!(preview.contains("## X.509 Certificate"));
        assert!(preview.contains(&expected));
        assert!(preview.contains("127.0.0.1"));
    }

    #[test]
    fn oversized_certificate_is_rejected() {
        let bytes = vec![0_u8; MAX_CERT_BYTES + 1];
        let err = inspect_cert_bytes(&bytes, 0).expect_err("too big");
        assert!(err.to_string().contains("4 MiB"), "{err}");
        assert!(inspect_cert_bytes(b"not a certificate", 0).is_err());
    }

    #[test]
    fn matches_global_query_accepts_jwt_pem_and_cert_context_only() {
        let plugin = JwtCertPlugin::new();
        assert!(plugin.matches_global_query(HS256_TOKEN));
        assert!(plugin.matches_global_query(&format!("decode {HS256_TOKEN}")));
        assert!(
            plugin.matches_global_query(
                "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----"
            )
        );
        assert!(!plugin.matches_global_query("hello world"));
        assert!(!plugin.matches_global_query("a.b.c"));
        assert!(!plugin.matches_global_query("cert"));
        assert!(!plugin.matches_global_query("jwt"));
        assert!(!plugin.matches_global_query("/tmp/nope.pem"));
        assert!(plugin.matches_global_query("jwt /tmp/nope.pem"));
        assert!(plugin.matches_global_query("cert ./leaf.crt"));
        assert!(plugin.matches_global_query("x509 ca.cer"));
        assert!(plugin.matches_global_query("证书 server.der"));
        assert!(plugin.matches_global_query("校验证书 chain.pem"));

        plugin.set_active_context(None, vec![PathBuf::from("notes.txt")]);
        assert!(!plugin.matches_global_query("cert"));
        plugin.set_active_context(
            None,
            vec![
                PathBuf::from("/tmp/notes.txt"),
                PathBuf::from("/tmp/ca.PEM"),
            ],
        );
        assert!(plugin.matches_global_query("cert"));
        assert!(plugin.matches_global_query("x509"));
        assert!(plugin.matches_global_query("证书"));
        assert!(plugin.matches_global_query("校验证书"));
        assert!(plugin.matches_global_query("jwt"));
        assert!(!plugin.matches_global_query("hello world"));

        let cloned = plugin.clone();
        cloned.set_active_context(None, vec![PathBuf::from("only.der")]);
        assert!(plugin.matches_global_query("cert"));
        assert!(!plugin.matches_global_query("hello world"));
    }

    #[tokio::test]
    async fn query_emits_jwt_and_certificate_items_from_text_or_files() {
        let cert = sample_cert();
        let pem = cert.to_pem();
        let der = cert.encode();
        let dir = tempfile::tempdir().unwrap();
        let pem_path = dir.path().join("leaf.pem");
        let der_path = dir.path().join("leaf.der");
        let huge_path = dir.path().join("huge.cer");
        fs::write(&pem_path, &pem).unwrap();
        fs::write(&der_path, &der).unwrap();
        fs::write(&huge_path, vec![0_u8; MAX_CERT_BYTES + 1]).unwrap();

        let plugin = JwtCertPlugin::new();
        let cancel = CancellationToken::new();
        let jwt_items = plugin.run_query(&global(HS256_TOKEN), &cancel).await;
        assert_eq!(jwt_items[0].badge.as_deref(), Some("Valid"));
        assert!(
            jwt_items[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("### Payload")
        );
        assert!(copy_text(&jwt_items[0].primary_action).contains("1234567890"));
        assert!(
            plugin
                .run_query(&global("hello world"), &cancel)
                .await
                .is_empty()
        );

        let pasted = plugin
            .run_query(&global(&format!("prefix\n{pem}")), &cancel)
            .await;
        assert_eq!(pasted.len(), 1);
        assert_eq!(
            copy_text(&pasted[0].primary_action),
            inspect_cert_bytes(&der, now_secs())
                .unwrap()
                .fingerprint_sha256
        );
        assert_eq!(pasted[0].secondary_actions[0].label, "Copy Subject/SANs");
        assert_eq!(pasted[0].secondary_actions[1].label, "Copy PEM info");
        assert!(
            pasted[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("leaf.spark.example")
        );

        let from_path = plugin
            .run_query(&global(&format!("jwt {}", pem_path.display())), &cancel)
            .await;
        assert_eq!(from_path.len(), 1);
        assert_eq!(
            from_path[0].path.as_deref(),
            Some(pem_path.to_str().unwrap())
        );

        plugin.set_active_context(Some(dir.path().to_path_buf()), vec![der_path.clone()]);
        let selected = plugin.run_query(&global("证书"), &cancel).await;
        assert_eq!(selected.len(), 1);
        assert!(
            selected[0]
                .preview_text
                .as_deref()
                .unwrap()
                .contains("SHA-256")
        );
        assert_eq!(
            selected[0].path.as_deref(),
            Some(der_path.to_str().unwrap())
        );

        let relative = plugin.run_query(&triggered("leaf.pem"), &cancel).await;
        assert_eq!(relative.len(), 1);
        assert_eq!(relative[0].title, "leaf.spark.example");

        let huge = plugin
            .run_query(&global(&format!("cert {}", huge_path.display())), &cancel)
            .await;
        assert_eq!(huge.len(), 1);
        assert_eq!(huge[0].title, "Unable to inspect certificate");
        assert!(huge[0].subtitle.contains("4 MiB"), "{}", huge[0].subtitle);
    }
}
