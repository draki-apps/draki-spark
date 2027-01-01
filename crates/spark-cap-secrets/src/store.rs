use crate::acl::Unsupported;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Backend {
    #[cfg(target_os = "macos")]
    Keychain,
    Unsupported,
}

/// Keychain-backed secret store. Construct [`SecretStore::unsupported`] in tests.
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
            #[cfg(target_os = "macos")]
            backend: Backend::Keychain,
            #[cfg(not(target_os = "macos"))]
            backend: Backend::Unsupported,
        }
    }

    /// Backend that never prompts and never touches the OS keychain.
    pub fn unsupported() -> Self {
        Self {
            backend: Backend::Unsupported,
        }
    }

    pub fn is_biometric_supported(&self) -> bool {
        match self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain => true,
            Backend::Unsupported => false,
        }
    }

    pub fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<Vec<u8>>> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain => crate::keychain::get_secret(service, account),
            Backend::Unsupported => Err(Unsupported.into()),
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
            #[cfg(target_os = "macos")]
            Backend::Keychain => {
                crate::keychain::set_secret(service, account, secret, require_biometry)
            }
            Backend::Unsupported => {
                let _ = (secret, require_biometry);
                Err(Unsupported.into())
            }
        }
    }

    pub fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        validate_label("service", service)?;
        validate_label("account", account)?;
        match self.backend {
            #[cfg(target_os = "macos")]
            Backend::Keychain => crate::keychain::delete_secret(service, account),
            Backend::Unsupported => Err(Unsupported.into()),
        }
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
