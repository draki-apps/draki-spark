//! RAII zeroizing byte buffer for decrypted secret material.

use std::fmt;
use std::mem::MaybeUninit;
use std::ops::Deref;
use std::sync::atomic::{Ordering, compiler_fence};

use crate::error::SecretError;

/// Overwrites `bytes` with zeroes using volatile stores so the compiler cannot elide the wipe.
pub fn zeroize_slice(bytes: &mut [u8]) {
    for slot in bytes {
        // SAFETY: `slot` is a valid, aligned, mutable reference to an initialized `u8`.
        unsafe { std::ptr::write_volatile(slot, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned secret byte buffer whose contents and spare capacity are volatile-zeroized on drop.
///
/// Intentionally omits [`fmt::Display`] so secret material cannot be accidentally interpolated
/// into user-facing strings or logs; [`fmt::Debug`] always emits a redacted placeholder.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// Copies `bytes` into an exact-capacity zeroizing buffer without spare capacity.
    #[must_use]
    pub fn from_slice(bytes: &[u8]) -> Self {
        let mut exact = Self::zeroed(bytes.len());
        exact.as_mut_slice().copy_from_slice(bytes);
        exact
    }

    #[must_use]
    pub fn zeroed(len: usize) -> Self {
        Self(vec![0u8; len])
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.0
    }

    /// Validates and borrows the secret as UTF-8 without copying or echoing invalid bytes.
    pub fn as_utf8(&self) -> Result<&str, SecretError> {
        std::str::from_utf8(&self.0).map_err(|_| SecretError::InvalidUtf8)
    }
}

impl From<Vec<u8>> for SecretBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
    }
}

impl From<&[u8]> for SecretBytes {
    fn from(bytes: &[u8]) -> Self {
        Self::from_slice(bytes)
    }
}

impl From<String> for SecretBytes {
    fn from(secret: String) -> Self {
        Self::new(secret.into_bytes())
    }
}

impl From<&str> for SecretBytes {
    fn from(secret: &str) -> Self {
        Self::from_slice(secret.as_bytes())
    }
}

impl Deref for SecretBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl AsRef<[u8]> for SecretBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for SecretBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretBytes([REDACTED; {}])", self.0.len())
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        zeroize_slice(&mut self.0);
        for slot in self.0.spare_capacity_mut() {
            // SAFETY: `slot` is a valid, aligned, mutable `MaybeUninit<u8>` within the allocation.
            unsafe { std::ptr::write_volatile(slot, MaybeUninit::new(0)) };
        }
        compiler_fence(Ordering::SeqCst);
        self.0.clear();
    }
}
