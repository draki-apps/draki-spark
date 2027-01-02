//! macOS Security.framework generic-password items.
//!
//! Biometry is enforced by the item ACL (biometry current set OR device
//! passcode). Nothing is passed to the `security` CLI, so secrets never show
//! up in a process list via `-w`.

use std::ffi::{CString, c_char, c_void};
use std::os::raw::c_int;

use crate::acl::{SEC_ACCESS_USER_PRESENCE, biometric_or_passcode_flags};
use crate::error::{
    IdentifierField, MAX_READ_SECRET_BYTES, SecretError, classify_macos_status,
    validate_identifier, validate_secret_payload,
};
use crate::secret::SecretBytes;

pub(crate) const ERR_SEC_SUCCESS: i32 = 0;
pub(crate) const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
pub(crate) const ERR_SEC_DUPLICATE_ITEM: i32 = -25299;
pub(crate) const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = -25308;
const CF_STRING_UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFStringCreateWithCString(
        allocator: *const c_void,
        cstr: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: isize) -> *const c_void;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFDataGetLength(data: *const c_void) -> isize;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: *const c_void;
    static kSecClassGenericPassword: *const c_void;
    static kSecAttrService: *const c_void;
    static kSecAttrAccount: *const c_void;
    static kSecValueData: *const c_void;
    static kSecAttrAccessControl: *const c_void;
    static kSecAttrAccessible: *const c_void;
    static kSecAttrAccessibleWhenUnlockedThisDeviceOnly: *const c_void;
    static kSecReturnData: *const c_void;
    static kSecMatchLimit: *const c_void;
    static kSecMatchLimitOne: *const c_void;
    static kSecUseDataProtectionKeychain: *const c_void;
    static kSecUseAuthenticationUI: *const c_void;
    static kSecUseAuthenticationUIFail: *const c_void;
    fn SecItemAdd(attributes: *const c_void, result: *mut *const c_void) -> c_int;
    fn SecItemCopyMatching(query: *const c_void, result: *mut *const c_void) -> c_int;
    fn SecItemUpdate(query: *const c_void, attributes_to_update: *const c_void) -> c_int;
    fn SecItemDelete(query: *const c_void) -> c_int;
    fn SecAccessControlCreateWithFlags(
        allocator: *const c_void,
        protection: *const c_void,
        flags: usize,
        error: *mut *const c_void,
    ) -> *const c_void;
}

struct CfRef(*const c_void);

impl CfRef {
    fn new(ptr: *const c_void, context: &'static str) -> Result<Self, SecretError> {
        if ptr.is_null() {
            return Err(SecretError::BackendFailure {
                backend: "macOS keychain",
                operation: context,
                detail: "CoreFoundation allocation returned null".to_owned(),
            });
        }
        Ok(Self(ptr))
    }

    fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for CfRef {
    fn drop(&mut self) {
        // SAFETY: `self.0` was validated non-null at construction and owns a +1 CF retain count.
        unsafe { CFRelease(self.0) }
    }
}

pub(crate) struct PreparedUpsert {
    _service: CfRef,
    _account: CfRef,
    _secret: CfRef,
    _access: Option<CfRef>,
    query: CfRef,
    update_attributes: CfRef,
    add_attributes: CfRef,
}

pub(crate) fn has_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    ensure_not_unit_test()?;
    // SAFETY: All CF dictionary inputs are valid +1 retained CF objects scoped to `probe_secret`.
    unsafe { probe_secret(service, account) }
}

pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    ensure_not_unit_test()?;
    // SAFETY: All CF objects and output buffers are validated before dereferencing.
    unsafe { copy_secret(service, account) }
}

pub(crate) fn set_secret(
    service: &str,
    account: &str,
    secret: &[u8],
    require_biometry: bool,
) -> anyhow::Result<()> {
    ensure_not_unit_test()?;
    // SAFETY: Construct all CF strings, secret data, ACL, and dictionaries BEFORE mutating Keychain.
    unsafe {
        let prepared = prepare_upsert(service, account, secret, require_biometry)?;
        upsert_with_ops(
            || SecItemUpdate(prepared.query.as_ptr(), prepared.update_attributes.as_ptr()),
            || SecItemAdd(prepared.add_attributes.as_ptr(), std::ptr::null_mut()),
        )
    }
}

pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    ensure_not_unit_test()?;
    // SAFETY: Query dictionary holds valid retained CF strings for the duration of `SecItemDelete`.
    unsafe { delete_item(service, account) }
}

/// Maps a non-interactive metadata probe status to existence without decrypting secret payloads.
pub(crate) fn probe_status_to_exists(status: i32) -> anyhow::Result<bool> {
    match status {
        ERR_SEC_SUCCESS | ERR_SEC_INTERACTION_NOT_ALLOWED => Ok(true),
        ERR_SEC_ITEM_NOT_FOUND => Ok(false),
        other => Err(classify_macos_status("probe", other).into()),
    }
}

/// Executes atomic `SecItemUpdate` first, falls back to `SecItemAdd` on `errSecItemNotFound`,
/// and retries `SecItemUpdate` once if a concurrent writer caused `errSecDuplicateItem`.
pub(crate) fn upsert_with_ops(
    mut update: impl FnMut() -> i32,
    add: impl FnOnce() -> i32,
) -> anyhow::Result<()> {
    let status = update();
    if status == ERR_SEC_SUCCESS {
        return Ok(());
    }
    if status != ERR_SEC_ITEM_NOT_FOUND {
        return Err(classify_macos_status("update", status).into());
    }
    let add_status = add();
    if add_status == ERR_SEC_SUCCESS {
        return Ok(());
    }
    if add_status == ERR_SEC_DUPLICATE_ITEM {
        let retry_status = update();
        if retry_status == ERR_SEC_SUCCESS {
            return Ok(());
        }
        return Err(classify_macos_status("update", retry_status).into());
    }
    Err(classify_macos_status("write", add_status).into())
}

fn ensure_not_unit_test() -> Result<(), SecretError> {
    if cfg!(test) {
        return Err(SecretError::BackendUnavailable {
            backend: "macOS keychain",
            detail: "live OS keychain access is disabled in unit tests".to_owned(),
        });
    }
    Ok(())
}

unsafe fn validated_cf_labels(service: &str, account: &str) -> Result<(CfRef, CfRef), SecretError> {
    validate_identifier(IdentifierField::Service, service)?;
    validate_identifier(IdentifierField::Account, account)?;
    Ok((unsafe { cf_string(service)? }, unsafe {
        cf_string(account)?
    }))
}

unsafe fn password_dict(
    service: &CfRef,
    account: &CfRef,
    extra: &[(*const c_void, *const c_void)],
) -> Result<CfRef, SecretError> {
    let mut pairs = Vec::with_capacity(4 + extra.len());
    unsafe {
        pairs.push((kSecClass, kSecClassGenericPassword));
        pairs.push((kSecAttrService, service.as_ptr()));
        pairs.push((kSecAttrAccount, account.as_ptr()));
        pairs.push((kSecUseDataProtectionKeychain, kCFBooleanTrue));
    }
    pairs.extend_from_slice(extra);
    unsafe { cf_dict(&pairs) }
}

unsafe fn probe_secret(service: &str, account: &str) -> anyhow::Result<bool> {
    let (service, account) = unsafe { validated_cf_labels(service, account)? };
    let query = unsafe {
        password_dict(
            &service,
            &account,
            &[
                (kSecMatchLimit, kSecMatchLimitOne),
                (kSecUseAuthenticationUI, kSecUseAuthenticationUIFail),
            ],
        )?
    };
    let status = unsafe { SecItemCopyMatching(query.as_ptr(), std::ptr::null_mut()) };
    probe_status_to_exists(status)
}

unsafe fn copy_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    let (service, account) = unsafe { validated_cf_labels(service, account)? };
    let query = unsafe {
        password_dict(
            &service,
            &account,
            &[
                (kSecReturnData, kCFBooleanTrue),
                (kSecMatchLimit, kSecMatchLimitOne),
            ],
        )?
    };
    let mut result = std::ptr::null();
    let status = unsafe { SecItemCopyMatching(query.as_ptr(), &mut result) };
    if status == ERR_SEC_ITEM_NOT_FOUND {
        return Ok(None);
    }
    if status != ERR_SEC_SUCCESS || result.is_null() {
        if !result.is_null() {
            unsafe { CFRelease(result) };
        }
        return Err(classify_macos_status("read", status).into());
    }
    let data = CfRef::new(result, "read")?;
    let Ok(len) = usize::try_from(unsafe { CFDataGetLength(data.as_ptr()) }) else {
        return Err(SecretError::CorruptPayload {
            detail: "macOS keychain item reported a negative length",
        }
        .into());
    };
    if len > MAX_READ_SECRET_BYTES {
        return Err(SecretError::PayloadTooLarge {
            len,
            max: MAX_READ_SECRET_BYTES,
        }
        .into());
    }
    let mut secret = SecretBytes::zeroed(len);
    if len > 0 {
        let bytes = unsafe { CFDataGetBytePtr(data.as_ptr()) };
        if bytes.is_null() {
            return Err(SecretError::BackendFailure {
                backend: "macOS keychain",
                operation: "read",
                detail: "CFData byte pointer is null".to_owned(),
            }
            .into());
        }
        unsafe { std::ptr::copy_nonoverlapping(bytes, secret.as_mut_slice().as_mut_ptr(), len) };
    }
    Ok(Some(secret))
}

pub(crate) unsafe fn prepare_upsert(
    service: &str,
    account: &str,
    secret: &[u8],
    require_biometry: bool,
) -> anyhow::Result<PreparedUpsert> {
    let (service, account) = unsafe { validated_cf_labels(service, account)? };
    validate_secret_payload(secret)?;
    let secret = unsafe { cf_data(secret)? };
    let access = if require_biometry {
        Some(unsafe { create_access_control()? })
    } else {
        None
    };
    let query = unsafe { password_dict(&service, &account, &[])? };
    let policy_pair = match access.as_ref() {
        Some(access) => unsafe { (kSecAttrAccessControl, access.as_ptr()) },
        None => unsafe {
            (
                kSecAttrAccessible,
                kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            )
        },
    };
    let value_and_policy = [unsafe { (kSecValueData, secret.as_ptr()) }, policy_pair];
    let update_attributes = unsafe { cf_dict(&value_and_policy)? };
    let add_attributes = unsafe { password_dict(&service, &account, &value_and_policy)? };
    Ok(PreparedUpsert {
        _service: service,
        _account: account,
        _secret: secret,
        _access: access,
        query,
        update_attributes,
        add_attributes,
    })
}

unsafe fn delete_item(service: &str, account: &str) -> anyhow::Result<()> {
    let (service, account) = unsafe { validated_cf_labels(service, account)? };
    let query = unsafe { password_dict(&service, &account, &[])? };
    let status = unsafe { SecItemDelete(query.as_ptr()) };
    if status != ERR_SEC_SUCCESS && status != ERR_SEC_ITEM_NOT_FOUND {
        return Err(classify_macos_status("delete", status).into());
    }
    Ok(())
}

unsafe fn create_access_control() -> Result<CfRef, SecretError> {
    let protection = unsafe { kSecAttrAccessibleWhenUnlockedThisDeviceOnly };
    let mut access = unsafe {
        SecAccessControlCreateWithFlags(
            std::ptr::null(),
            protection,
            biometric_or_passcode_flags(),
            std::ptr::null_mut(),
        )
    };
    if access.is_null() {
        access = unsafe {
            SecAccessControlCreateWithFlags(
                std::ptr::null(),
                protection,
                SEC_ACCESS_USER_PRESENCE,
                std::ptr::null_mut(),
            )
        };
    }
    CfRef::new(access, "acl").map_err(|_| SecretError::BackendUnavailable {
        backend: "macOS keychain",
        detail: "biometric access control is unavailable".to_owned(),
    })
}

unsafe fn cf_string(text: &str) -> Result<CfRef, SecretError> {
    let cstring = CString::new(text).map_err(|_| SecretError::BackendFailure {
        backend: "macOS keychain",
        operation: "cf_string",
        detail: "identifier contains interior NUL".to_owned(),
    })?;
    let ptr =
        unsafe { CFStringCreateWithCString(std::ptr::null(), cstring.as_ptr(), CF_STRING_UTF8) };
    CfRef::new(ptr, "cf_string")
}

unsafe fn cf_data(bytes: &[u8]) -> Result<CfRef, SecretError> {
    let len = isize::try_from(bytes.len()).map_err(|_| SecretError::PayloadTooLarge {
        len: bytes.len(),
        max: crate::error::MAX_SECRET_BYTES,
    })?;
    let ptr = unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), len) };
    CfRef::new(ptr, "cf_data")
}

unsafe fn cf_dict(pairs: &[(*const c_void, *const c_void)]) -> Result<CfRef, SecretError> {
    let keys: Vec<*const c_void> = pairs.iter().map(|pair| pair.0).collect();
    let values: Vec<*const c_void> = pairs.iter().map(|pair| pair.1).collect();
    let len = isize::try_from(pairs.len()).map_err(|_| SecretError::BackendFailure {
        backend: "macOS keychain",
        operation: "cf_dict",
        detail: "dictionary pair count overflowed isize".to_owned(),
    })?;
    let ptr = unsafe {
        CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            len,
            std::ptr::addr_of!(kCFTypeDictionaryKeyCallBacks),
            std::ptr::addr_of!(kCFTypeDictionaryValueCallBacks),
        )
    };
    CfRef::new(ptr, "cf_dict")
}
