//! Encrypted vault commands. UI text never includes secrets or passwords.

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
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
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    if lower.starts_with("pw") || input.trigger.as_deref() == Some("pw") {
        return Ok(password_rows(24));
    }
    if lower.starts_with("ed25519") || input.trigger.as_deref() == Some("ed25519") {
        return Ok(vec![row(
            "ssh",
            "Generate an Ed25519 SSH key",
            "Comment stays public",
            "SSH",
            2_000,
            "ssh",
            terms,
        )]);
    }
    if !triggered
        && !matches!(
            lower.as_str(),
            "otp" | "totp" | "2fa" | "mfa" | "验证码" | "动态口令" | "两步验证"
        )
        && !lower.starts_with("otpauth://")
    {
        return Ok(Vec::new());
    }
    if lower.starts_with("add ") {
        let uri = terms.split_once(' ').map(|(_, rest)| rest).unwrap_or("");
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
    if lower.starts_with("unlock ") || lower == "unlock" {
        return Ok(vec![row(
            "unlock",
            "Unlock vault",
            "Press Enter to unlock. The master password is not shown.",
            "Unlock",
            2_100,
            "unlock",
            terms.strip_prefix("unlock").unwrap_or("").trim(),
        )]);
    }
    let context = host.get_context()?;
    let path = format!(
        "{}/{}",
        context.config_dir.trim_end_matches('/'),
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
    let mut items = Vec::new();
    for account in &document.accounts {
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
        let label = if account.account.is_empty() {
            account.issuer.clone()
        } else {
            format!("{} · {}", account.issuer, account.account)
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
            score: if matched {
                1_000 + SITE_MATCH_BOOST
            } else {
                1_000
            },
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
    let _ = lower;
    Ok(items)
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
    if !text.len().is_multiple_of(2) {
        return Err("bad key".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).map_err(|err| err.to_string()))
        .collect()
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
            placeholder: "otp unlock, otp add, pw, or ed25519".into(),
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
