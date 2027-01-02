//! Windows Credential Manager (`advapi32` DPAPI-backed generic credentials).
//!
//! Credentials are stored under target `dev.draki.spark:<service>:<account>` with
//! `CRED_TYPE_GENERIC` and `CRED_PERSIST_LOCAL_MACHINE`. Raw credential blobs
//! returned by `CredReadW` are volatile-zeroized in place before `CredFree`.

#[cfg(any(target_os = "windows", test))]
use crate::error::{IdentifierField, SecretError, validate_identifier};
#[cfg(target_os = "windows")]
use crate::error::{classify_windows_error, validate_secret_payload};
#[cfg(any(target_os = "windows", test))]
use crate::secret::{SecretBytes, zeroize_slice};

#[cfg(any(target_os = "windows", test))]
pub(crate) const TARGET_PREFIX: &str = "dev.draki.spark";
#[cfg(any(target_os = "windows", test))]
pub(crate) const CRED_TYPE_GENERIC: u32 = 1;
#[cfg(any(target_os = "windows", test))]
pub(crate) const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
#[cfg(any(target_os = "windows", test))]
pub(crate) const CRED_MAX_CREDENTIAL_BLOB_SIZE: usize = 5 * 512;
#[cfg(any(target_os = "windows", test))]
pub(crate) const CRED_MAX_GENERIC_TARGET_NAME_LENGTH: usize = 32_767;

#[cfg(target_os = "windows")]
const ERROR_NOT_FOUND: u32 = 1168;

#[cfg(target_os = "windows")]
#[repr(C)]
struct FileTime {
    _low_date_time: u32,
    _high_date_time: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct CredentialW {
    _flags: u32,
    _cred_type: u32,
    _target_name: *mut u16,
    _comment: *mut u16,
    _last_written: FileTime,
    credential_blob_size: u32,
    credential_blob: *mut u8,
    _persist: u32,
    _attribute_count: u32,
    _attributes: *mut std::ffi::c_void,
    _target_alias: *mut u16,
    _user_name: *mut u16,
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
#[cfg(any(target_os = "windows", test))]
pub(crate) fn format_target_name(service: &str, account: &str) -> anyhow::Result<String> {
    validate_identifier(IdentifierField::Service, service)?;
    validate_identifier(IdentifierField::Account, account)?;
    let encoded_service = encode_target_part(service);
    let encoded_account = encode_target_part(account);
    let target = format!("{TARGET_PREFIX}:{encoded_service}:{encoded_account}");
    let utf16_len = target.encode_utf16().count();
    if utf16_len > CRED_MAX_GENERIC_TARGET_NAME_LENGTH {
        return Err(SecretError::BackendFailure {
            backend: "Windows Credential Manager",
            operation: "target_name",
            detail: format!(
                "target name exceeds {CRED_MAX_GENERIC_TARGET_NAME_LENGTH} UTF-16 code units"
            ),
        }
        .into());
    }
    Ok(target)
}

#[cfg(any(target_os = "windows", test))]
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
#[cfg(any(target_os = "windows", test))]
pub(crate) fn encode_wide_nul(text: &str) -> anyhow::Result<Vec<u16>> {
    if text.contains('\0') {
        return Err(SecretError::BackendFailure {
            backend: "Windows Credential Manager",
            operation: "encode_wide",
            detail: "credential string contains an interior NUL".to_owned(),
        }
        .into());
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    Ok(wide)
}

/// Validates that a secret payload fits within `CRED_MAX_CREDENTIAL_BLOB_SIZE` (2560 bytes).
#[cfg(any(target_os = "windows", test))]
pub(crate) fn validate_blob_len(len: usize) -> anyhow::Result<u32> {
    if len > CRED_MAX_CREDENTIAL_BLOB_SIZE {
        return Err(SecretError::PayloadTooLarge {
            len,
            max: CRED_MAX_CREDENTIAL_BLOB_SIZE,
        }
        .into());
    }
    u32::try_from(len).map_err(|_| {
        SecretError::PayloadTooLarge {
            len,
            max: CRED_MAX_CREDENTIAL_BLOB_SIZE,
        }
        .into()
    })
}

/// Copies `[blob_ptr .. blob_ptr + blob_size]` into [`SecretBytes`] and volatile-zeroizes the raw buffer.
///
/// # Safety
/// When `blob_size > 0`, `blob_ptr` must point to a valid, writable allocation of at least `blob_size` bytes.
#[cfg(any(target_os = "windows", test))]
pub(crate) unsafe fn extract_and_zeroize_raw_blob(
    blob_ptr: *mut u8,
    blob_size: usize,
) -> anyhow::Result<SecretBytes> {
    if blob_size == 0 {
        return Ok(SecretBytes::new(Vec::new()));
    }
    if blob_ptr.is_null() {
        return Err(SecretError::BackendFailure {
            backend: "Windows Credential Manager",
            operation: "read",
            detail: "Windows credential blob pointer is null".to_owned(),
        }
        .into());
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
fn ensure_not_unit_test() -> Result<(), SecretError> {
    if cfg!(test) {
        return Err(SecretError::BackendUnavailable {
            backend: "Windows Credential Manager",
            detail: "live OS credential store access is disabled in unit tests".to_owned(),
        });
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    ensure_not_unit_test()?;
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
        return Err(classify_windows_error("read", code).into());
    }
    let guard = CredGuard(cred_ptr);
    if guard.0.is_null() {
        return Err(SecretError::BackendFailure {
            backend: "Windows Credential Manager",
            operation: "read",
            detail: "CredReadW returned a null credential pointer".to_owned(),
        }
        .into());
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
    ensure_not_unit_test()?;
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
        return Err(classify_windows_error("probe", code).into());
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
    ensure_not_unit_test()?;
    validate_secret_payload(secret)?;
    let blob_size = validate_blob_len(secret.len())?;
    let target = format_target_name(service, account)?;
    let mut target_wide = encode_wide_nul(&target)?;
    let mut account_wide = encode_wide_nul(account)?;
    let mut blob = SecretBytes::from_slice(secret);
    let blob_ptr = if blob.is_empty() {
        std::ptr::null_mut()
    } else {
        blob.as_mut_slice().as_mut_ptr()
    };
    let cred = CredentialW {
        _flags: 0,
        _cred_type: CRED_TYPE_GENERIC,
        _target_name: target_wide.as_mut_ptr(),
        _comment: std::ptr::null_mut(),
        _last_written: FileTime {
            _low_date_time: 0,
            _high_date_time: 0,
        },
        credential_blob_size: blob_size,
        credential_blob: blob_ptr,
        _persist: CRED_PERSIST_LOCAL_MACHINE,
        _attribute_count: 0,
        _attributes: std::ptr::null_mut(),
        _target_alias: std::ptr::null_mut(),
        _user_name: account_wide.as_mut_ptr(),
    };
    // SAFETY: All pointers in `cred` outlive `CredWriteW`; `blob` zeroizes on drop.
    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        return Err(classify_windows_error("write", code).into());
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    ensure_not_unit_test()?;
    let target = format_target_name(service, account)?;
    let target_wide = encode_wide_nul(&target)?;
    // SAFETY: `target_wide` is NUL-terminated UTF-16.
    let ok = unsafe { CredDeleteW(target_wide.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let code = unsafe { GetLastError() };
        if code == ERROR_NOT_FOUND {
            return Ok(());
        }
        return Err(classify_windows_error("delete", code).into());
    }
    Ok(())
}
