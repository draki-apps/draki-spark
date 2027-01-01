//! RAII zeroizing byte buffer for decrypted secret material.

use std::fmt;
use std::mem::MaybeUninit;
use std::ops::Deref;
use std::sync::atomic::{Ordering, compiler_fence};

/// Overwrites `bytes` with zeroes using volatile stores so the compiler cannot elide the wipe.
pub fn zeroize_slice(bytes: &mut [u8]) {
    for slot in bytes {
        // SAFETY: `slot` is a valid, aligned, mutable reference to an initialized `u8`.
        unsafe { std::ptr::write_volatile(slot, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

/// Owned secret byte buffer whose contents and spare capacity are volatile-zeroized on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretBytes(Vec<u8>);

impl SecretBytes {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn zeroed(len: usize) -> Self {
        Self(vec![0u8; len])
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.0
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.0
    }
}

impl From<Vec<u8>> for SecretBytes {
    fn from(bytes: Vec<u8>) -> Self {
        Self::new(bytes)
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
