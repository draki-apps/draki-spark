//! OS secret storage for Spark plugins.
//!
//! - **macOS**: Security.framework generic-password items with optional biometry-or-passcode ACL.
//! - **Windows**: Credential Manager (`advapi32` DPAPI-backed `CRED_TYPE_GENERIC`) under
//!   `dev.draki.spark:<service>:<account>`.
//! - **Linux**: GNOME Keyring / Freedesktop Secret Service via `secret-tool` (`stdin`-only secret
//!   piping with bounded 10s timeout).
//! - **Headless / Tests**: Poison-tolerant, zeroizing [`MemoryVault`] and [`SecretStore::memory`].
//! - **Other platforms**: Return [`Unsupported`].

mod acl;
mod error;
mod linux;
mod linux_runner;
mod secret;
mod store;
mod vault;
mod windows;

#[cfg(target_os = "macos")]
mod keychain;

pub use acl::{
    SEC_ACCESS_BIOMETRY_CURRENT_SET, SEC_ACCESS_DEVICE_PASSCODE, SEC_ACCESS_OR,
    SEC_ACCESS_USER_PRESENCE, Unsupported, biometric_or_passcode_flags,
};
pub use error::{
    IdentifierErrorReason, IdentifierField, MAX_IDENTIFIER_BYTES, MAX_SECRET_BYTES, SecretError,
    SecretErrorKind, classify_error,
};
pub use secret::{SecretBytes, zeroize_slice};
pub use store::SecretStore;
pub use vault::MemoryVault;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_hardening;
#[cfg(test)]
mod tests_parity;
#[cfg(test)]
mod tests_platform;
