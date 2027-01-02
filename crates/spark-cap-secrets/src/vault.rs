//! Hermetic, poison-tolerant, zeroizing in-memory secret vault for headless and test execution.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};

use crate::error::{IdentifierField, validate_identifier, validate_secret_payload};
use crate::secret::SecretBytes;

type VaultMap = HashMap<(String, String), SecretBytes>;

/// Acquires `mutex` without panicking if an earlier caller panicked while holding the lock.
fn lock_poison_safe<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Thread-safe, poison-tolerant in-memory secret vault whose values are stored as [`SecretBytes`]
/// so overwrites, deletions, and drops volatile-zeroize secret buffers automatically.
#[derive(Default)]
pub struct MemoryVault {
    entries: Mutex<VaultMap>,
}

impl MemoryVault {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        lock_poison_safe(&self.entries).len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Removes and zeroizes every stored secret in the vault.
    pub fn clear(&self) {
        lock_poison_safe(&self.entries).clear();
    }

    pub fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        let guard = lock_poison_safe(&self.entries);
        Ok(guard.contains_key(&(service.to_owned(), account.to_owned())))
    }

    pub fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        let guard = lock_poison_safe(&self.entries);
        Ok(guard
            .get(&(service.to_owned(), account.to_owned()))
            .map(|stored| SecretBytes::from_slice(stored.as_slice())))
    }

    pub fn get_secret_utf8(&self, service: &str, account: &str) -> anyhow::Result<Option<String>> {
        let Some(bytes) = self.get_secret(service, account)? else {
            return Ok(None);
        };
        Ok(Some(bytes.as_utf8()?.to_owned()))
    }

    pub fn set_secret(&self, service: &str, account: &str, secret: &[u8]) -> anyhow::Result<()> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        validate_secret_payload(secret)?;
        let entry = SecretBytes::from_slice(secret);
        let previous = {
            let mut guard = lock_poison_safe(&self.entries);
            guard.insert((service.to_owned(), account.to_owned()), entry)
        };
        drop(previous);
        Ok(())
    }

    pub fn set_secret_utf8(
        &self,
        service: &str,
        account: &str,
        secret: &str,
    ) -> anyhow::Result<()> {
        self.set_secret(service, account, secret.as_bytes())
    }

    pub fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        validate_identifier(IdentifierField::Service, service)?;
        validate_identifier(IdentifierField::Account, account)?;
        let removed = {
            let mut guard = lock_poison_safe(&self.entries);
            guard.remove(&(service.to_owned(), account.to_owned()))
        };
        drop(removed);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn poison_for_test(&self) {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = lock_poison_safe(&self.entries);
            panic!("intentional mutex poison for recovery test");
        }));
    }
}

impl fmt::Debug for MemoryVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryVault")
            .field("entry_count", &self.len())
            .finish()
    }
}

impl Drop for MemoryVault {
    fn drop(&mut self) {
        lock_poison_safe(&self.entries).clear();
    }
}
