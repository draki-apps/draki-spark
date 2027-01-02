//! Encrypted vault commands. UI text never includes secrets or passwords.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem, Scorer,
    SparkGuestPlugin, WasmHost, action_copy,
};

use super::crypto::{VAULT_FILE_NAME, open_with_key};
use super::passwords::generate_passwords;
use super::totp::{
    Account, SITE_MATCH_BOOST, browser_host, current_code, domain_matches, parse_otpauth,
};

pub(crate) const KEYCHAIN_ACCOUNT: &str = "vault";

struct TotpVault;

#[derive(serde::Serialize, serde::Deserialize, Default)]
pub(crate) struct VaultDocument {
    pub(crate) accounts: Vec<Account>,
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let terms = input.terms.trim();
    let lower = terms.to_ascii_lowercase();
    let trigger = input.trigger.as_deref().map(str::trim).unwrap_or("");
    let triggered = !trigger.is_empty();

    if trigger.eq_ignore_ascii_case("pw") || (!triggered && is_word_command(&lower, "pw")) {
        let arg = if trigger.eq_ignore_ascii_case("pw") {
            terms
        } else {
            command_rest(terms, "pw")
        };
        let length = arg
            .parse::<usize>()
            .ok()
            .map(|len| len.clamp(8, 128))
            .unwrap_or(24);
        return Ok(password_rows(length));
    }
    if trigger.eq_ignore_ascii_case("ed25519") || (!triggered && is_word_command(&lower, "ed25519"))
    {
        let comment = if trigger.eq_ignore_ascii_case("ed25519") {
            terms
        } else {
            command_rest(terms, "ed25519")
        };
        return Ok(vec![row(
            "ssh",
            "Generate an Ed25519 SSH key",
            "Copies OpenSSH public key to clipboard (comment stays public)",
            "SSH",
            2_000,
            "ssh",
            comment,
        )]);
    }

    let global_otp_keyword = matches!(
        lower.as_str(),
        "otp" | "totp" | "2fa" | "mfa" | "验证码" | "动态口令" | "两步验证"
    );
    if !triggered && !global_otp_keyword && !lower.starts_with("otpauth://") {
        return Ok(Vec::new());
    }
    if is_word_command(&lower, "add") {
        let uri = command_rest(terms, "add");
        if uri.is_empty() {
            return Ok(vec![row(
                "add",
                "Add TOTP account",
                "otp add otpauth://totp/Issuer:account?secret=...",
                "Add",
                2_200,
                "hint",
                "",
            )]);
        }
        parse_otpauth(uri)?;
        return Ok(vec![row(
            "add",
            "Add TOTP account",
            "The secret is encrypted and not shown",
            "Add",
            2_200,
            "add",
            uri,
        )]);
    }
    if lower.starts_with("otpauth://") {
        parse_otpauth(terms)?;
        return Ok(vec![row(
            "add",
            "Add TOTP account",
            "The secret is encrypted and not shown",
            "Add",
            2_200,
            "add",
            terms,
        )]);
    }
    if is_word_command(&lower, "setup") {
        let password = command_rest(terms, "setup");
        let subtitle = if password.is_empty() {
            "otp setup <password> (at least 8 characters)"
        } else {
            "Press Enter to create vault. The master password is not shown."
        };
        return Ok(vec![row(
            "setup",
            "Create vault",
            subtitle,
            "Setup",
            2_150,
            "setup",
            password,
        )]);
    }
    if is_word_command(&lower, "unlock") {
        let password = command_rest(terms, "unlock");
        return Ok(vec![row(
            "unlock",
            "Unlock vault",
            "Press Enter to unlock. The master password is not shown.",
            "Unlock",
            2_100,
            "unlock",
            password,
        )]);
    }

    let context = host.get_context()?;
    let path = format!(
        "{}/{}",
        context.config_dir.trim_end_matches(['/', '\\']),
        VAULT_FILE_NAME
    );
    let Some(bytes) = host.fs_read_bytes(&path).ok() else {
        return Ok(vec![row(
            "setup",
            "Create vault",
            "otp setup <password>",
            "Setup",
            900,
            "setup",
            "",
        )]);
    };
    let key = host
        .secret_get(KEYCHAIN_ACCOUNT)?
        .ok_or_else(|| "Vault is locked".to_owned())?;
    let envelope: super::crypto::Envelope =
        serde_json::from_slice(&bytes).map_err(|_| "Vault file is damaged".to_owned())?;
    let raw_key = hex_decode(&key)?;
    let plain = open_with_key(&raw_key, &envelope)?;
    let document: VaultDocument =
        serde_json::from_slice(&plain).map_err(|_| "Vault file is damaged".to_owned())?;
    let host_name = context.browser_url.as_deref().and_then(browser_host);
    let now = host.now_unix_ms() / 1000;
    let filter_terms = if !triggered && global_otp_keyword {
        ""
    } else {
        terms
    };
    let mut scorer = Scorer::new(filter_terms);
    let mut items = Vec::new();
    for account in &document.accounts {
        let label = if account.account.is_empty() {
            account.issuer.clone()
        } else {
            format!("{} · {}", account.issuer, account.account)
        };
        let domains = account.domains.join(" ");
        let Some(text_score) = scorer.score(&[
            account.issuer.as_str(),
            account.account.as_str(),
            label.as_str(),
            domains.as_str(),
        ]) else {
            continue;
        };
        let matched = host_name.as_deref().is_some_and(|host_name| {
            account
                .domains
                .iter()
                .any(|domain| domain_matches(host_name, domain))
        });
        let (code, remaining) = current_code(account, now)?;
        let badge = if matched {
            format!("Current Site · {remaining}s")
        } else {
            format!("{remaining}s")
        };
        items.push(ResultItem {
            id: format!("totp:{}", account.id),
            title: format!("{label}  {code}"),
            subtitle: format!("{} · {}s", account.issuer, account.period),
            icon_key: "key".into(),
            badge: Some(badge),
            path: None,
            preview_text: None,
            autocomplete: None,
            score: 1_000 + text_score + if matched { SITE_MATCH_BOOST } else { 0 },
            primary_action: ItemAction {
                id: "copy-code".into(),
                label: "Copy code".into(),
                shortcut_hint: "↩".into(),
                icon_key: Some("copy".into()),
                kind: ActionKind::PluginExecute,
                target: account.id.clone(),
                app_name: None,
            },
            secondary_actions: vec![action_copy("copy-label", &label)],
            control: None,
        });
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.score));
    let cap = usize::try_from(input.limit).unwrap_or(usize::MAX);
    if cap > 0 && items.len() > cap {
        items.truncate(cap);
    }
    Ok(items)
}

fn is_word_command(lower: &str, cmd: &str) -> bool {
    lower == cmd
        || lower
            .strip_prefix(cmd)
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
}

fn command_rest<'a>(terms: &'a str, cmd: &str) -> &'a str {
    terms.get(cmd.len()..).unwrap_or("").trim()
}

fn password_rows(length: usize) -> Vec<ResultItem> {
    match generate_passwords(length) {
        Ok(options) => vec![
            secret_row("strong", "Strong password", &options.strong, 2_300),
            secret_row("url", "URL-safe password", &options.url_safe, 2_200),
            secret_row("phrase", "Passphrase", &options.passphrase, 2_100),
        ],
        Err(err) => vec![row(
            "pw-error",
            "Could not generate passwords",
            &err,
            "Password",
            1,
            "hint",
            "",
        )],
    }
}

fn secret_row(id: &str, title: &str, secret: &str, score: i64) -> ResultItem {
    ResultItem {
        id: format!("totp-pw-{id}"),
        title: title.into(),
        subtitle: format!("{title} · hidden until copied"),
        icon_key: "key".into(),
        badge: Some("Password".into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: ItemAction {
            id: "copy-secret".into(),
            label: "Copy".into(),
            shortcut_hint: "↩".into(),
            icon_key: Some("copy".into()),
            kind: ActionKind::CopyText,
            target: secret.into(),
            app_name: None,
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    score: i64,
    action: &str,
    payload: &str,
) -> ResultItem {
    ResultItem {
        id: format!("totp:{id}"),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "key".into(),
        badge: Some(badge.into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score,
        primary_action: ItemAction {
            id: action.into(),
            label: title.into(),
            shortcut_hint: "↩".into(),
            icon_key: None,
            kind: ActionKind::PluginExecute,
            target: payload.into(),
            app_name: None,
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(crate) fn hex_decode(text: &str) -> Result<Vec<u8>, String> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err("bad key".into());
    }
    let hex_nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let (pairs, _) = bytes.as_chunks::<2>();
    let mut out = Vec::with_capacity(pairs.len());
    for &[hi_b, lo_b] in pairs {
        let (Some(hi), Some(lo)) = (hex_nibble(hi_b), hex_nibble(lo_b)) else {
            return Err("bad key".into());
        };
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

impl SparkGuestPlugin for TotpVault {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "totp-vault".into(),
            name: "TOTP Vault".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Encrypted TOTP codes, passwords, and Ed25519 keys".into(),
            default_trigger: "otp".into(),
            icon_key: "key".into(),
            accent_hex: "#A855F7".into(),
            placeholder: "otp setup, otp unlock, otp add, pw, or ed25519".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        super::actions::execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(TotpVault);
