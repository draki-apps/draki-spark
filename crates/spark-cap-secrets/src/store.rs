use crate::acl::Unsupported;
use crate::secret::SecretBytes;

#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    Platform,
    Unsupported,
    #[cfg(test)]
    Memory,
}

#[cfg(test)]
type MemoryMap = HashMap<(String, String), Vec<u8>>;

#[cfg(test)]
fn memory_slots() -> &'static Mutex<MemoryMap> {
    static SLOTS: OnceLock<Mutex<MemoryMap>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// OS-backed secret store. Construct [`SecretStore::unsupported`] in tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretStore {
    backend: Backend,
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore {
    pub fn new() -> Self {
        Self {
            backend: Backend::Platform,
        }
    }

    /// Backend that never prompts and never touches the OS keychain.
    pub fn unsupported() -> Self {
        Self {
            backend: Backend::Unsupported,
        }
    }

    /// In-memory backend for migration tests. Never touches the OS keychain.
    #[cfg(test)]
    pub fn memory() -> Self {
        Self {
            backend: Backend::Memory,
        }
    }

    /// Reads `service`. When that item is missing and `legacy_service` is set, copies it forward.
    ///
    /// The copy is written without biometry so later reads stay on the current namespace.
    pub fn get_secret_with_legacy(
        &self,
        service: &str,
        legacy_service: Option<&str>,
        account: &str,
    ) -> anyhow::Result<Option<SecretBytes>> {
        if let Some(bytes) = self.get_secret(service, account)? {
            return Ok(Some(bytes));
        }
        let Some(legacy) = legacy_service.filter(|legacy| *legacy != service) else {
            return Ok(None);
        };
        let Some(bytes) = self.get_secret(legacy, account)? else {
            return Ok(None);
        };
        self.set_secret(service, account, &bytes, false)?;
        Ok(Some(bytes))
    }

    pub fn is_biometric_supported(&self) -> bool {
        match self.backend {
            Backend::Platform => {
                if spark_core::bdd_fixture::active().is_some_and(|fixture| fixture.has_secrets()) {
                    return true;
                }
                cfg!(target_os = "macos")
            }
            Backend::Unsupported => false,
            #[cfg(test)]
            Backend::Memory => false,
        }
    }

    pub fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && let Some(value) = fixture.get_secret(service, account)
                {
                    if let Some(mut raw) = value {
                        crate::secret::zeroize_slice(&mut raw);
                        return Ok(true);
                    }
                    return Ok(false);
                }
                platform_has_secret(service, account)
            }
            Backend::Unsupported => Err(Unsupported.into()),
            #[cfg(test)]
            Backend::Memory => Ok(memory_slots()
                .lock()
                .expect("secret memory lock")
                .contains_key(&(service.to_string(), account.to_string()))),
        }
    }

    pub fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && let Some(value) = fixture.get_secret(service, account)
                {
                    return Ok(value.map(SecretBytes::new));
                }
                platform_get_secret(service, account)
            }
            Backend::Unsupported => Err(Unsupported.into()),
            #[cfg(test)]
            Backend::Memory => Ok(memory_slots()
                .lock()
                .expect("secret memory lock")
                .get(&(service.to_string(), account.to_string()))
                .cloned()
                .map(SecretBytes::new)),
        }
    }

    pub fn set_secret(
        &self,
        service: &str,
        account: &str,
        secret: &[u8],
        require_biometry: bool,
    ) -> anyhow::Result<()> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && fixture.set_secret(service, account, secret)
                {
                    return Ok(());
                }
                platform_set_secret(service, account, secret, require_biometry)
            }
            Backend::Unsupported => {
                let _ = (secret, require_biometry);
                Err(Unsupported.into())
            }
            #[cfg(test)]
            Backend::Memory => {
                let _ = require_biometry;
                memory_slots()
                    .lock()
                    .expect("secret memory lock")
                    .insert((service.to_string(), account.to_string()), secret.to_vec());
                Ok(())
            }
        }
    }

    pub fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && fixture.delete_secret(service, account)
                {
                    return Ok(());
                }
                platform_delete_secret(service, account)
            }
            Backend::Unsupported => Err(Unsupported.into()),
            #[cfg(test)]
            Backend::Memory => {
                memory_slots()
                    .lock()
                    .expect("secret memory lock")
                    .remove(&(service.to_string(), account.to_string()));
                Ok(())
            }
        }
    }
}

fn platform_has_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    #[cfg(target_os = "macos")]
    {
        Ok(crate::keychain::get_secret(service, account)?.is_some())
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::has_secret(service, account)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::has_secret(service, account)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(Unsupported.into())
    }
}

fn platform_get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    #[cfg(target_os = "macos")]
    {
        crate::keychain::get_secret(service, account)
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::get_secret(service, account)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::get_secret(service, account)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(Unsupported.into())
    }
}

fn platform_set_secret(
    service: &str,
    account: &str,
    secret: &[u8],
    require_biometry: bool,
) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::keychain::set_secret(service, account, secret, require_biometry)
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::set_secret(service, account, secret, require_biometry)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::set_secret(service, account, secret, require_biometry)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (service, account, secret, require_biometry);
        Err(Unsupported.into())
    }
}

fn platform_delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    {
        crate::keychain::delete_secret(service, account)
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::delete_secret(service, account)
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::delete_secret(service, account)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (service, account);
        Err(Unsupported.into())
    }
}

fn validate_label(kind: &str, value: &str) -> anyhow::Result<()> {
    if value.is_empty() {
        anyhow::bail!("{kind} must not be empty");
    }
    if value.chars().any(|ch| ch == '\0' || ch.is_control()) {
        anyhow::bail!("{kind} contains a NUL or control character");
    }
    if value.len() > 256 {
        anyhow::bail!("{kind} is too long");
    }
    Ok(())
}
