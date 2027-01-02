//! Vault mutations. Toasts never include the master password or TOTP secret.

use crown::aead::Aead;
use spark_plugin_guest::{ActionOutcome, HostApi, outcome_copy, outcome_toast};

use super::crypto::{VAULT_FILE_NAME, open, open_with_key, seal};
use super::guest::{KEYCHAIN_ACCOUNT, VaultDocument, hex_decode};
use super::passwords::generate_ed25519;
use super::totp::{current_code, parse_otpauth};

pub fn execute_with(
    host: &impl HostApi,
    action_id: &str,
    payload: &str,
) -> Result<ActionOutcome, String> {
    let context = host.get_context()?;
    let path = format!(
        "{}/{}",
        context.config_dir.trim_end_matches(['/', '\\']),
        VAULT_FILE_NAME
    );
    match action_id {
        "setup" | "unlock" => {
            if payload.trim().len() < 8 {
                return Err("master password must be at least 8 characters".into());
            }
            let existing = host.fs_read_bytes(&path).ok();
            if let Some(bytes) = existing {
                open(payload, &bytes)?;
            } else if action_id == "setup" {
                let document =
                    serde_json::to_vec(&VaultDocument::default()).map_err(|err| err.to_string())?;
                let sealed = seal(payload, &document)?;
                host.fs_write_bytes(&path, &sealed, true)?;
            } else {
                return Err("Vault does not exist".into());
            }
            let envelope: super::crypto::Envelope =
                serde_json::from_slice(&host.fs_read_bytes(&path)?)
                    .map_err(|err| err.to_string())?;
            let key =
                super::crypto::derive(payload, &super::crypto::b64_decode(&envelope.salt_b64)?)?;
            host.secret_set(KEYCHAIN_ACCOUNT, &hex(key.as_slice()), true)?;
            Ok(outcome_toast(if action_id == "setup" {
                "Vault created and unlocked"
            } else {
                "Vault unlocked"
            }))
        }
        "add" => {
            let account = parse_otpauth(payload)?;
            let key = host
                .secret_get(KEYCHAIN_ACCOUNT)?
                .ok_or_else(|| "Vault is locked".to_owned())?;
            let bytes = host.fs_read_bytes(&path)?;
            let envelope: super::crypto::Envelope =
                serde_json::from_slice(&bytes).map_err(|_| "Vault file is damaged".to_owned())?;
            let raw_key = hex_decode(&key)?;
            let plain = open_with_key(&raw_key, &envelope)?;
            let mut document: VaultDocument = serde_json::from_slice(&plain).unwrap_or_default();
            if let Some(existing) = document
                .accounts
                .iter_mut()
                .find(|item| item.id == account.id)
            {
                *existing = account;
            } else {
                document.accounts.push(account);
            }
            let sealed = reseal(&envelope, &key, &document)?;
            host.fs_write_bytes(&path, &sealed, true)?;
            Ok(outcome_toast("Account saved"))
        }
        "copy-code" => {
            let key = host
                .secret_get(KEYCHAIN_ACCOUNT)?
                .ok_or_else(|| "Vault is locked".to_owned())?;
            let bytes = host.fs_read_bytes(&path)?;
            let envelope: super::crypto::Envelope =
                serde_json::from_slice(&bytes).map_err(|_| "Vault file is damaged".to_owned())?;
            let raw_key = hex_decode(&key)?;
            let plain = open_with_key(&raw_key, &envelope)?;
            let document: VaultDocument =
                serde_json::from_slice(&plain).map_err(|_| "Vault file is damaged".to_owned())?;
            let account = document
                .accounts
                .iter()
                .find(|account| account.id == payload)
                .ok_or_else(|| "unknown account".to_owned())?;
            let (code, _) = current_code(account, host.now_unix_ms() / 1000)?;
            let outcome = outcome_copy(code.replace(' ', ""));
            if outcome.toast.as_deref() == Some(&account.secret_b32) {
                return Err("refusing to show a secret".into());
            }
            Ok(outcome)
        }
        "ssh" => {
            let comment = payload.trim();
            let comment = if comment.is_empty() { "spark" } else { comment };
            let key = generate_ed25519(comment)?;
            Ok(outcome_copy(key.public_line))
        }
        "hint" => Ok(outcome_toast("Try again")),
        other => Err(format!("unsupported vault action `{other}`")),
    }
}

fn reseal(
    envelope: &super::crypto::Envelope,
    key_hex: &str,
    document: &VaultDocument,
) -> Result<Vec<u8>, String> {
    let key = hex_decode(key_hex)?;
    let plain = serde_json::to_vec(document).map_err(|err| err.to_string())?;
    let nonce = {
        let mut bytes = vec![0u8; 12];
        crown::rng::OsRng
            .try_fill_bytes(&mut bytes)
            .map_err(|err| err.to_string())?;
        bytes
    };
    let cipher = crown::aead::AesGcm::new(&key).map_err(|err| err.to_string())?;
    let mut body = plain;
    let tag = cipher
        .seal_in_place_separate_tag(&mut body, &nonce, b"spark-totp-vault-v1")
        .map_err(|err| err.to_string())?;
    let next = super::crypto::Envelope {
        schema_version: envelope.schema_version,
        kdf: envelope.kdf.clone(),
        salt_b64: envelope.salt_b64.clone(),
        nonce_b64: super::crypto::b64(&nonce),
        ciphertext_b64: super::crypto::b64(&body),
        tag_b64: super::crypto::b64(&tag),
    };
    serde_json::to_vec_pretty(&next).map_err(|err| err.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
