//! otpauth parsing and live code formatting. Secrets stay out of labels.

use crown::otp::{try_totp, try_totp_sha256, try_totp_sha512};
use serde::{Deserialize, Serialize};
use url::Url;

pub const SITE_MATCH_BOOST: i64 = 3_500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TotpAlgo {
    Sha1,
    Sha256,
    Sha512,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub issuer: String,
    pub account: String,
    pub domains: Vec<String>,
    pub secret_b32: String,
    pub digits: u8,
    pub period: u64,
    pub algorithm: TotpAlgo,
}

pub fn parse_otpauth(uri: &str) -> Result<Account, String> {
    let url = Url::parse(uri.trim()).map_err(|_| "invalid otpauth URI".to_owned())?;
    if url.scheme() != "otpauth" || url.host_str() != Some("totp") {
        return Err("invalid otpauth URI".into());
    }
    let label = percent_decode(url.path().trim_start_matches('/'));
    let (issuer, account) = split_label(&label);
    let query_issuer = url
        .query_pairs()
        .find(|(key, _)| key == "issuer")
        .map(|(_, value)| value.into_owned());
    let issuer = query_issuer
        .filter(|value| !value.is_empty())
        .unwrap_or(issuer);
    let secret = url
        .query_pairs()
        .find(|(key, _)| key == "secret")
        .map(|(_, value)| value.into_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "otpauth URI is missing a secret".to_owned())?;
    let digits = url
        .query_pairs()
        .find(|(key, _)| key == "digits")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(6);
    let period = url
        .query_pairs()
        .find(|(key, _)| key == "period")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(30);
    let algorithm = match url
        .query_pairs()
        .find(|(key, _)| key == "algorithm")
        .map(|(_, value)| value.to_ascii_lowercase())
        .as_deref()
    {
        Some("sha256") => TotpAlgo::Sha256,
        Some("sha512") => TotpAlgo::Sha512,
        _ => TotpAlgo::Sha1,
    };
    if !(6..=10).contains(&digits) || period == 0 {
        return Err("invalid TOTP parameters".into());
    }
    decode_base32(&secret)?;
    let domains = infer_domains(&issuer);
    let id = account_id(&issuer, &account);
    Ok(Account {
        id,
        issuer,
        account,
        domains,
        secret_b32: secret,
        digits,
        period,
        algorithm,
    })
}

fn account_id(issuer: &str, account: &str) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in issuer
        .to_ascii_lowercase()
        .bytes()
        .chain(std::iter::once(b':'))
        .chain(account.to_ascii_lowercase().bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("acct-{hash:016x}")
}

pub fn current_code(account: &Account, now_secs: u64) -> Result<(String, u64), String> {
    let secret = decode_base32(&account.secret_b32)?;
    let code = match account.algorithm {
        TotpAlgo::Sha1 => try_totp(
            &secret,
            now_secs,
            account.period,
            account.digits as usize,
            0,
        ),
        TotpAlgo::Sha256 => try_totp_sha256(
            &secret,
            now_secs,
            account.period,
            account.digits as usize,
            0,
        ),
        TotpAlgo::Sha512 => try_totp_sha512(
            &secret,
            now_secs,
            account.period,
            account.digits as usize,
            0,
        ),
    }
    .map_err(|err| err.to_string())?;
    let raw = format!("{code:0width$}", width = account.digits as usize);
    let remaining = account.period - (now_secs % account.period);
    Ok((format_code(&raw), remaining))
}

pub fn format_code(raw: &str) -> String {
    let split = match raw.len() {
        6 => 3,
        8 => 4,
        length if length >= 2 => length / 2,
        _ => return raw.to_owned(),
    };
    let Some((left, right)) = raw.split_at_checked(split) else {
        return raw.to_owned();
    };
    format!("{left} {right}")
}

pub fn domain_matches(host: &str, domain: &str) -> bool {
    let host = host.trim_matches('.');
    let domain = domain.trim_matches('.');
    if domain.is_empty() {
        return false;
    }
    if host.eq_ignore_ascii_case(domain) {
        return true;
    }
    let Some(split) = host.len().checked_sub(domain.len()) else {
        return false;
    };
    let Some((prefix, suffix)) = host.split_at_checked(split) else {
        return false;
    };
    prefix.ends_with('.') && suffix.eq_ignore_ascii_case(domain)
}

pub fn browser_host(url: &str) -> Option<String> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    Some(parsed.host_str()?.trim_matches('.').to_ascii_lowercase())
}

fn infer_domains(issuer: &str) -> Vec<String> {
    let slug = issuer
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '.')
        .collect::<String>()
        .to_ascii_lowercase();
    if slug.contains('.') {
        vec![slug]
    } else if slug.is_empty() {
        Vec::new()
    } else {
        vec![format!("{slug}.com")]
    }
}

fn split_label(label: &str) -> (String, String) {
    match label.split_once(':') {
        Some((issuer, account)) => (issuer.trim().to_owned(), account.trim().to_owned()),
        None => (label.trim().to_owned(), String::new()),
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[index + 1]), hex(bytes[index + 2]))
        {
            out.push((hi << 4) | lo);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub fn decode_base32(input: &str) -> Result<Vec<u8>, String> {
    let filtered = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=')
        .map(|byte| byte.to_ascii_uppercase())
        .collect::<Vec<_>>();
    if filtered.is_empty() {
        return Err("empty secret".into());
    }
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0;
    for byte in filtered {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'2'..=b'7' => byte - b'2' + 26,
            _ => return Err("invalid base32 secret".into()),
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}
