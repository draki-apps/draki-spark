//! OS secret storage for Spark plugins.
//!
//! - **macOS**: Security.framework generic-password items with optional biometry-or-passcode ACL.
//! - **Windows**: Credential Manager (`advapi32` DPAPI-backed `CRED_TYPE_GENERIC`) under
//!   `dev.draki.spark:<service>:<account>`.
//! - **Linux**: GNOME Keyring / Freedesktop Secret Service via `secret-tool` (`stdin`-only secret
//!   piping with bounded 10s timeout).
//! - **Other platforms**: Return [`Unsupported`].

mod acl;
mod linux;
mod secret;
mod store;
mod windows;

#[cfg(target_os = "macos")]
mod keychain;

pub use acl::{SEC_ACCESS_USER_PRESENCE, Unsupported, biometric_or_passcode_flags};
pub use secret::{SecretBytes, zeroize_slice};
pub use store::SecretStore;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_platform;
