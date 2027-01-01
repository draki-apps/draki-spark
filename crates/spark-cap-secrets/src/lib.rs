//! OS secret storage for Spark plugins.
//!
//! macOS items are written through Security.framework with a biometry-or-passcode
//! access-control list when requested. Other platforms return [`Unsupported`]
//! and never shell out to a keychain CLI.

mod acl;
mod secret;
mod store;

#[cfg(target_os = "macos")]
mod keychain;

pub use acl::{SEC_ACCESS_USER_PRESENCE, Unsupported, biometric_or_passcode_flags};
pub use secret::{SecretBytes, zeroize_slice};
pub use store::SecretStore;

#[cfg(test)]
mod tests;
