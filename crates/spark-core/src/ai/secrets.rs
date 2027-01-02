use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{Ordering, compiler_fence};

use anyhow::bail;

use super::config::AiProviderKind;
use crate::stores::io::lock_poison_tolerant;

/// Keychain service namespace for Spark's built-in Quick AI providers.
pub const AI_SECRET_SERVICE: &str = "dev.draki.spark.ai";

/// Maximum credential size accepted by [`SecretStore`] helpers (16 KiB, matching `spark-cap-secrets`).
const MAX_SECRET_BYTES: usize = 16 * 1024;

/// Returns `(service, account)` = `("dev.draki.spark.ai", "<provider>")`.
pub const fn secret_slot(provider: AiProviderKind) -> (&'static str, &'static str) {
    (AI_SECRET_SERVICE, provider.as_str())
}

/// Canonical `dev.draki.spark.ai:<provider>` keychain slot identifier.
pub fn secret_key_id(provider: AiProviderKind) -> String {
    let (service, account) = secret_slot(provider);
    format!("{service}:{account}")
}

/// Capability-aligned secret storage abstraction matching `spark-cap-secrets`.
pub trait SecretStore: Send + Sync {
    fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool>;
    fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<String>>;
    fn set_secret(&self, service: &str, account: &str, secret: &str) -> anyhow::Result<()>;
    fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()>;
}

/// Null-object secret store for environments without an OS keychain backend.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedSecretStore;

impl SecretStore for UnsupportedSecretStore {
    fn has_secret(&self, _service: &str, _account: &str) -> anyhow::Result<bool> {
        bail!("OS keychain secret storage is unsupported in this environment")
    }

    fn get_secret(&self, _service: &str, _account: &str) -> anyhow::Result<Option<String>> {
        bail!("OS keychain secret storage is unsupported in this environment")
    }

    fn set_secret(&self, _service: &str, _account: &str, _secret: &str) -> anyhow::Result<()> {
        bail!("OS keychain secret storage is unsupported in this environment")
    }

    fn delete_secret(&self, _service: &str, _account: &str) -> anyhow::Result<()> {
        bail!("OS keychain secret storage is unsupported in this environment")
    }
}

/// Poison-tolerant, zeroizing in-memory [`SecretStore`] for deterministic unit tests and sandboxes.
#[derive(Default)]
pub struct InMemorySecretStore {
    slots: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl InMemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether an exact `<service>:<account>` key (such as
    /// `"dev.draki.spark.ai:openai"`) is stored.
    pub fn contains_slot_key(&self, slot_key: &str) -> bool {
        lock_poison_tolerant(&self.slots).contains_key(slot_key)
    }

    pub fn len(&self) -> usize {
        lock_poison_tolerant(&self.slots).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl fmt::Debug for InMemorySecretStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.len();
        formatter
            .debug_struct("InMemorySecretStore")
            .field("slot_count", &count)
            .finish()
    }
}

impl Drop for InMemorySecretStore {
    fn drop(&mut self) {
        let mut guard = lock_poison_tolerant(&self.slots);
        for bytes in guard.values_mut() {
            zeroize_vec(bytes);
        }
        guard.clear();
    }
}

impl SecretStore for InMemorySecretStore {
    fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        let key = format_slot_key(service, account)?;
        let guard = lock_poison_tolerant(&self.slots);
        Ok(guard.contains_key(&key))
    }

    fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<String>> {
        let key = format_slot_key(service, account)?;
        let raw = {
            let guard = lock_poison_tolerant(&self.slots);
            guard.get(&key).cloned()
        };
        let Some(mut bytes) = raw else {
            return Ok(None);
        };
        let decoded = std::str::from_utf8(&bytes)
            .map(str::to_owned)
            .map_err(|_| anyhow::anyhow!("stored secret is not valid UTF-8"));
        zeroize_vec(&mut bytes);
        decoded.map(Some)
    }

    fn set_secret(&self, service: &str, account: &str, secret: &str) -> anyhow::Result<()> {
        let key = format_slot_key(service, account)?;
        validate_secret_value(secret)?;
        let previous = {
            let mut guard = lock_poison_tolerant(&self.slots);
            guard.insert(key, secret.as_bytes().to_vec())
        };
        if let Some(mut old) = previous {
            zeroize_vec(&mut old);
        }
        Ok(())
    }

    fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        let key = format_slot_key(service, account)?;
        let removed = {
            let mut guard = lock_poison_tolerant(&self.slots);
            guard.remove(&key)
        };
        if let Some(mut old) = removed {
            zeroize_vec(&mut old);
        }
        Ok(())
    }
}

pub fn has_provider_api_key<S: SecretStore + ?Sized>(
    store: &S,
    provider: AiProviderKind,
) -> anyhow::Result<bool> {
    let (service, account) = secret_slot(provider);
    store.has_secret(service, account)
}

pub fn get_provider_api_key<S: SecretStore + ?Sized>(
    store: &S,
    provider: AiProviderKind,
) -> anyhow::Result<Option<String>> {
    let (service, account) = secret_slot(provider);
    store.get_secret(service, account)
}

pub fn set_provider_api_key<S: SecretStore + ?Sized>(
    store: &S,
    provider: AiProviderKind,
    api_key: &str,
) -> anyhow::Result<()> {
    let trimmed = api_key.trim();
    validate_secret_value(trimmed)?;
    let (service, account) = secret_slot(provider);
    store.set_secret(service, account, trimmed)
}

pub fn clear_provider_api_key<S: SecretStore + ?Sized>(
    store: &S,
    provider: AiProviderKind,
) -> anyhow::Result<()> {
    let (service, account) = secret_slot(provider);
    store.delete_secret(service, account)
}

/// Produces a UI-safe masked preview (`"sk-p••••1234"`) that never reveals full credentials.
pub fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

fn format_slot_key(service: &str, account: &str) -> anyhow::Result<String> {
    validate_label("service", service)?;
    validate_label("account", account)?;
    Ok(format!("{service}:{account}"))
}

fn validate_label(kind: &str, value: &str) -> anyhow::Result<()> {
    if value.is_empty() {
        bail!("{kind} must not be empty");
    }
    if value.len() > 256 {
        bail!("{kind} exceeds 256 bytes");
    }
    if value.chars().any(char::is_control) {
        bail!("{kind} contains a control character");
    }
    Ok(())
}

fn validate_secret_value(secret: &str) -> anyhow::Result<()> {
    if secret.is_empty() {
        bail!("API key must not be empty");
    }
    if secret.len() > MAX_SECRET_BYTES {
        bail!("API key exceeds {MAX_SECRET_BYTES} bytes");
    }
    if secret.chars().any(char::is_control) {
        bail!("API key must not contain control characters");
    }
    Ok(())
}

fn zeroize_vec(bytes: &mut Vec<u8>) {
    let cap = bytes.capacity();
    if bytes.len() < cap {
        bytes.resize(cap, 0);
    }
    for slot in bytes.as_mut_slice() {
        // SAFETY: `slot` is a valid, aligned, mutable reference to an initialized `u8`.
        unsafe { std::ptr::write_volatile(slot, 0) };
    }
    compiler_fence(Ordering::SeqCst);
    bytes.clear();
}
