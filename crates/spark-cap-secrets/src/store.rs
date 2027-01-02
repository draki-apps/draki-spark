use std::fmt;
use std::sync::OnceLock;

use crate::error::{
    IdentifierField, unsupported_error, validate_identifier, validate_secret_payload,
};
use crate::secret::SecretBytes;
use crate::vault::MemoryVault;

#[derive(Clone, Copy)]
enum Backend {
    Platform,
    Unsupported,
    Memory(&'static MemoryVault),
}

impl PartialEq for Backend {
    fn eq(&self, other: &Self) -> bool {
        match (*self, *other) {
            (Self::Platform, Self::Platform) | (Self::Unsupported, Self::Unsupported) => true,
            (Self::Memory(lhs), Self::Memory(rhs)) => std::ptr::eq(lhs, rhs),
            _ => false,
        }
    }
}

impl Eq for Backend {}

impl fmt::Debug for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Platform => f.write_str("Platform"),
            Self::Unsupported => f.write_str("Unsupported"),
            Self::Memory(vault) => f.debug_tuple("Memory").field(vault).finish(),
        }
    }
}

fn shared_memory_vault() -> &'static MemoryVault {
    static VAULT: OnceLock<MemoryVault> = OnceLock::new();
    VAULT.get_or_init(MemoryVault::new)
}

/// OS-backed or hermetic in-memory secret store.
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
    #[must_use]
    pub fn new() -> Self {
        Self {
            backend: Backend::Platform,
        }
    }

    /// Backend that never prompts and never touches the OS keychain.
    #[must_use]
    pub fn unsupported() -> Self {
        Self {
            backend: Backend::Unsupported,
        }
    }

    /// Process-shared zeroizing in-memory backend that never touches the OS keychain.
    #[must_use]
    pub fn memory() -> Self {
        Self::with_vault(shared_memory_vault())
    }

    /// Isolated zeroizing in-memory backend bound to `vault`.
    #[must_use]
    pub const fn with_vault(vault: &'static MemoryVault) -> Self {
        Self {
            backend: Backend::Memory(vault),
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
        if let Some(legacy) = legacy_service {
            validate_identifier(IdentifierField::Service, legacy)?;
        }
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

    #[must_use]
    pub fn is_biometric_supported(&self) -> bool {
        match self.backend {
            Backend::Platform => {
                if spark_core::bdd_fixture::active().is_some_and(|fixture| fixture.has_secrets()) {
                    return true;
                }
                cfg!(target_os = "macos")
            }
            Backend::Unsupported | Backend::Memory(_) => false,
        }
    }

    pub fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && let Some(value) = fixture.get_secret(service, account)
                {
                    if let Some(raw) = value {
                        drop(SecretBytes::new(raw));
                        return Ok(true);
                    }
                    return Ok(false);
                }
                platform_has_secret(service, account)
            }
            Backend::Unsupported => Err(unsupported_error()),
            Backend::Memory(vault) => vault.has_secret(service, account),
        }
    }

    pub fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && let Some(value) = fixture.get_secret(service, account)
                {
                    return Ok(value.map(SecretBytes::new));
                }
                platform_get_secret(service, account)
            }
            Backend::Unsupported => Err(unsupported_error()),
            Backend::Memory(vault) => vault.get_secret(service, account),
        }
    }

    /// Reads and validates a UTF-8 secret without echoing invalid bytes on error.
    pub fn get_secret_utf8(&self, service: &str, account: &str) -> anyhow::Result<Option<String>> {
        let Some(bytes) = self.get_secret(service, account)? else {
            return Ok(None);
        };
        Ok(Some(bytes.as_utf8()?.to_owned()))
    }

    pub fn set_secret(
        &self,
        service: &str,
        account: &str,
        secret: &[u8],
        require_biometry: bool,
    ) -> anyhow::Result<()> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        validate_secret_payload(secret)?;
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
                let _ = require_biometry;
                Err(unsupported_error())
            }
            Backend::Memory(vault) => {
                let _ = require_biometry;
                vault.set_secret(service, account, secret)
            }
        }
    }

    /// Writes a UTF-8 secret with full identifier and payload size bounds checks.
    pub fn set_secret_utf8(
        &self,
        service: &str,
        account: &str,
        secret: &str,
        require_biometry: bool,
    ) -> anyhow::Result<()> {
        self.set_secret(service, account, secret.as_bytes(), require_biometry)
    }

    pub fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        match self.backend {
            Backend::Platform => {
                if let Some(fixture) = spark_core::bdd_fixture::active()
                    && fixture.delete_secret(service, account)
                {
                    return Ok(());
                }
                platform_delete_secret(service, account)
            }
            Backend::Unsupported => Err(unsupported_error()),
            Backend::Memory(vault) => vault.delete_secret(service, account),
        }
    }
}

fn platform_has_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    #[cfg(target_os = "macos")]
    {
        crate::keychain::has_secret(service, account)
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
        Err(unsupported_error())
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
        Err(unsupported_error())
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
        Err(unsupported_error())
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
        Err(unsupported_error())
    }
}
