//! Windows Credential Manager (`advapi32` DPAPI-backed generic credentials).
//!
//! Credentials are stored under target `dev.draki.spark:<service>:<account>` with
//! `CRED_TYPE_GENERIC` and `CRED_PERSIST_LOCAL_MACHINE`. Raw credential blobs
//! returned by `CredReadW` are volatile-zeroized in place before `CredFree`.

#![cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]

use crate::secret::{SecretBytes, zeroize_slice};

pub(crate) const TARGET_PREFIX: &str = "dev.draki.spark";
pub(crate) const CRED_TYPE_GENERIC: u32 = 1;
pub(crate) const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
pub(crate) const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 5 * 512;
pub(crate) const CRED_MAX_GENERIC_TARGET_NAME_LENGTH: usize = 32_767;

#[cfg(target_os = "windows")]
const ERROR_NOT_FOUND: u32 = 1168;

#[allow(dead_code)]
#[repr(C)]
pub(crate) struct FileTime {
    pub(crate) low_date_time: u32,
    pub(crate) high_date_time: u32,
}

#[allow(dead_code)]
#[repr(C)]
pub(crate) struct CredentialW {
    pub(crate) flags: u32,
    pub(crate) cred_type: u32,
    pub(crate) target_name: *mut u16,
    pub(crate) comment: *mut u16,
    pub(crate) last_written: FileTime,
    pub(crate) credential_blob_size: u32,
    pub(crate) credential_blob: *mut u8,
    pub(crate) persist: u32,
    pub(crate) attribute_count: u32,
    pub(crate) attributes: *mut std::ffi::c_void,
    pub(crate) target_alias: *mut u16,
    pub(crate) user_name: *mut u16,
}

#[cfg(target_os = "windows")]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredReadW(
        target_name: *const u16,
        cred_type: u32,
        flags: u32,
        credential: *mut *mut CredentialW,
    ) -> i32;
    fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
    fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
    fn CredFree(buffer: *mut std::ffi::c_void);
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

/// Formats the canonical Windows Credential Manager target key `dev.draki.spark:<service>:<account>`,
/// percent-encoding `%` (`%25`) and `:` (`%3A`) in `service` and `account` to prevent delimiter collisions.
pub(crate) fn format_target_name(service: &str, account: &str) -> anyhow::Result<String> {
    validate_target_part("service", service)?;
    validate_target_part("account", account)?;
    let encoded_service = encode_target_part(service);
    let encoded_account = encode_target_part(account);
    let target = format!("{TARGET_PREFIX}:{encoded_service}:{encoded_account}");
    let utf16_len = target.encode_utf16().count();
    if utf16_len > CRED_MAX_GENERIC_TARGET_NAME_LENGTH {
        anyhow::bail!(
            "Windows credential target name exceeds {CRED_MAX_GENERIC_TARGET_NAME_LENGTH} UTF-16 units"
        );
    }
    Ok(target)
}

fn encode_target_part(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '%' => out.push_str("%25"),
            ':' => out.push_str("%3A"),
            _ => out.push(ch),
        }
    }
    out
}

/// Encodes a validated UTF-8 string as a NUL-terminated UTF-16 buffer for Win32 `W` APIs.
pub(crate) fn encode_wide_nul(text: &str) -> anyhow::Result<Vec<u16>> {
    if text.contains('\0') {
        anyhow::bail!("Windows credential string contains an interior NUL");
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    Ok(wide)
}

/// Validates that a secret payload fits within `CRED_MAX_CREDENTIAL_BLOB_SIZE` (2560 bytes).
pub(crate) fn validate_blob_len(len: usize) -> anyhow::Result<u32> {
    if len > CRED_MAX_CREDENTIAL_BLOB_SIZE {
        anyhow::bail!(
            "secret exceeds Windows Credential Manager limit ({len} > {CRED_MAX_CREDENTIAL_BLOB_SIZE} bytes)"
        );
    }
    u32::try_from(len).map_err(|_| anyhow::anyhow!("secret is too large"))
}

/// Copies `[blob_ptr .. blob_ptr + blob_size]` into [`SecretBytes`] and volatile-zeroizes the raw buffer.
///
/// # Safety
/// When `blob_size > 0`, `blob_ptr` must point to a valid, writable allocation of at least `blob_size` bytes.
pub(crate) unsafe fn extract_and_zeroize_raw_blob(
    blob_ptr: *mut u8,
    blob_size: usize,
) -> anyhow::Result<SecretBytes> {
    if blob_size == 0 {
        return Ok(SecretBytes::new(Vec::new()));
    }
    if blob_ptr.is_null() {
        anyhow::bail!("Windows credential blob pointer is null");
    }
    let mut secret = SecretBytes::zeroed(blob_size);
    // SAFETY: Caller guarantees `blob_ptr` is valid for `blob_size` bytes and does not overlap `secret`.
    unsafe {
        std::ptr::copy_nonoverlapping(blob_ptr, secret.as_mut_slice().as_mut_ptr(), blob_size);
        let raw_slice = std::slice::from_raw_parts_mut(blob_ptr, blob_size);
        zeroize_slice(raw_slice);
    }
    Ok(secret)
}

fn validate_target_part(kind: &str, value: &str) -> anyhow::Result<()> {
    if value.is_empty() {
        anyhow::bail!("{kind} must not be empty");
    }
    if value.chars().any(|ch| ch == '\0' || ch.is_control()) {
        anyhow::bail!("{kind} contains a NUL or control character");
    }
    Ok(())
}

#[cfg(target_os = "windows")]
struct CredGuard(*mut CredentialW);

#[cfg(target_os = "windows")]
impl Drop for CredGuard {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: `self.0` was allocated by `CredReadW` and remains valid until `CredFree`.
        unsafe {
            let cred = &mut *self.0;
            if !cred.credential_blob.is_null() && cred.credential_blob_size > 0 {
                let raw = std::slice::from_raw_parts_mut(
                    cred.credential_blob,
                    cred.credential_blob_size as usize,
                );
                zeroize_slice(raw);
            }
            CredFree(self.0.cast());
        }
    }
}

#[cfg(target_os = "windows")]
fn refuse_interactive_test() {
    if !cfg!(test) {
        return;
    }
    panic!("refusing to touch Windows Credential Manager from unit tests");
}

#[cfg(target_os = "windows")]
pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    refuse_interactive_test();
    let target = format_target_name(service, account)?;
    let target_wide = encode_wide_nul(&target)?;
    let mut cred_ptr: *mut CredentialW = std::ptr::null_mut();
    // SAFETY: `target_wide` is NUL-terminated UTF-16 and `cred_ptr` receives the allocated credential.
    let ok = unsafe { CredReadW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(None);
        }
        anyhow::bail!("Windows Credential Manager read failed (win32 error {code})");
    }
    let guard = CredGuard(cred_ptr);
    if guard.0.is_null() {
        anyhow::bail!("Windows Credential Manager returned a null credential");
    }
    // SAFETY: `guard.0` is non-null and owned until `guard` drops (`CredFree`).
    let secret = unsafe {
        let cred = &*guard.0;
        extract_and_zeroize_raw_blob(cred.credential_blob, cred.credential_blob_size as usize)?
    };
    Ok(Some(secret))
}

#[cfg(target_os = "windows")]
pub(crate) fn has_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    refuse_interactive_test();
    let target = format_target_name(service, account)?;
    let target_wide = encode_wide_nul(&target)?;
    let mut cred_ptr: *mut CredentialW = std::ptr::null_mut();
    // SAFETY: `target_wide` is NUL-terminated UTF-16; `CredGuard` zeroizes the blob before `CredFree`.
    let ok = unsafe { CredReadW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(false);
        }
        anyhow::bail!("Windows Credential Manager probe failed (win32 error {code})");
    }
    let _guard = CredGuard(cred_ptr);
    Ok(true)
}

#[cfg(target_os = "windows")]
pub(crate) fn set_secret(
    service: &str,
    account: &str,
    secret: &[u8],
    _require_biometry: bool,
) -> anyhow::Result<()> {
    refuse_interactive_test();
    let blob_size = validate_blob_len(secret.len())?;
    let target = format_target_name(service, account)?;
    let mut target_wide = encode_wide_nul(&target)?;
    let mut account_wide = encode_wide_nul(account)?;
    let mut blob = SecretBytes::new(secret.to_vec());
    let blob_ptr = if blob.is_empty() {
        std::ptr::null_mut()
    } else {
        blob.as_mut_slice().as_mut_ptr()
    };
    let cred = CredentialW {
        flags: 0,
        cred_type: CRED_TYPE_GENERIC,
        target_name: target_wide.as_mut_ptr(),
        comment: std::ptr::null_mut(),
        last_written: FileTime {
            low_date_time: 0,
            high_date_time: 0,
        },
        credential_blob_size: blob_size,
        credential_blob: blob_ptr,
        persist: CRED_PERSIST_LOCAL_MACHINE,
        attribute_count: 0,
        attributes: std::ptr::null_mut(),
        target_alias: std::ptr::null_mut(),
        user_name: account_wide.as_mut_ptr(),
    };
    // SAFETY: All pointers in `cred` outlive `CredWriteW`; `blob` zeroizes on drop.
    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        anyhow::bail!("Windows Credential Manager write failed (win32 error {code})");
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    refuse_interactive_test();
    let target = format_target_name(service, account)?;
    let target_wide = encode_wide_nul(&target)?;
    // SAFETY: `target_wide` is NUL-terminated UTF-16.
    let ok = unsafe { CredDeleteW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(());
        }
        anyhow::bail!("Windows Credential Manager delete failed (win32 error {code})");
    }
    Ok(())
}
