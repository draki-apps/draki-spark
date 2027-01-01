#![allow(unsafe_op_in_unsafe_fn)]
//! macOS Security.framework generic-password items.
//!
//! Biometry is enforced by the item ACL (biometry current set OR device
//! passcode). Nothing is passed to the `security` CLI, so secrets never show
//! up in a process list via `-w`.

use std::ffi::{CString, c_char, c_void};
use std::os::raw::c_int;

use crate::acl::{SEC_ACCESS_USER_PRESENCE, biometric_or_passcode_flags};
use crate::secret::SecretBytes;

pub(crate) const ERR_SEC_SUCCESS: i32 = 0;
pub(crate) const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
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
    fn new(ptr: *const c_void) -> anyhow::Result<Self> {
        if ptr.is_null() {
            anyhow::bail!("keychain core foundation object is null");
        }
        Ok(Self(ptr))
    }

    fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for CfRef {
    fn drop(&mut self) {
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

pub(crate) fn get_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    refuse_interactive_test();
    unsafe { copy_secret(service, account) }
}

pub(crate) fn set_secret(
    service: &str,
    account: &str,
    secret: &[u8],
    require_biometry: bool,
) -> anyhow::Result<()> {
    refuse_interactive_test();
    unsafe {
        // Construct all CF strings, secret data, ACL, and dictionaries BEFORE mutating Keychain.
        let prepared = prepare_upsert(service, account, secret, require_biometry)?;
        upsert_with_ops(
            || SecItemUpdate(prepared.query.as_ptr(), prepared.update_attributes.as_ptr()),
            || SecItemAdd(prepared.add_attributes.as_ptr(), std::ptr::null_mut()),
        )
    }
}

pub(crate) fn delete_secret(service: &str, account: &str) -> anyhow::Result<()> {
    refuse_interactive_test();
    unsafe { delete_item(service, account) }
}

/// Executes atomic `SecItemUpdate` first and falls back to `SecItemAdd` only on `errSecItemNotFound`.
pub(crate) fn upsert_with_ops(
    update: impl FnOnce() -> i32,
    add: impl FnOnce() -> i32,
) -> anyhow::Result<()> {
    let status = update();
    if status == ERR_SEC_SUCCESS {
        return Ok(());
    }
    if status != ERR_SEC_ITEM_NOT_FOUND {
        anyhow::bail!("keychain update failed ({status})");
    }
    let add_status = add();
    if add_status != ERR_SEC_SUCCESS {
        anyhow::bail!("keychain write failed ({add_status})");
    }
    Ok(())
}

fn refuse_interactive_test() {
    if !(cfg!(test)) {
        return;
    }
    panic!("refusing to touch the keychain from unit tests");
}

unsafe fn copy_secret(service: &str, account: &str) -> anyhow::Result<Option<SecretBytes>> {
    let service = cf_string(service)?;
    let account = cf_string(account)?;
    let query = cf_dict(&[
        (kSecClass, kSecClassGenericPassword),
        (kSecAttrService, service.as_ptr()),
        (kSecAttrAccount, account.as_ptr()),
        (kSecReturnData, kCFBooleanTrue),
        (kSecMatchLimit, kSecMatchLimitOne),
        (kSecUseDataProtectionKeychain, kCFBooleanTrue),
    ])?;
    let mut result = std::ptr::null();
    let status = unsafe { SecItemCopyMatching(query.as_ptr(), &mut result) };
    if status == ERR_SEC_ITEM_NOT_FOUND {
        return Ok(None);
    }
    if status != ERR_SEC_SUCCESS || result.is_null() {
        if !result.is_null() {
            unsafe { CFRelease(result) }
        }
        anyhow::bail!("keychain read failed ({status})");
    }
    let data = CfRef::new(result)?;
    let len = unsafe { CFDataGetLength(data.as_ptr()) };
    if len < 0 {
        anyhow::bail!("keychain secret has an invalid length");
    }
    let mut secret = SecretBytes::zeroed(len as usize);
    if len > 0 {
        let bytes = unsafe { CFDataGetBytePtr(data.as_ptr()) };
        if bytes.is_null() {
            anyhow::bail!("keychain secret is unreadable");
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes, secret.as_mut_slice().as_mut_ptr(), len as usize);
        }
    }
    Ok(Some(secret))
}

pub(crate) unsafe fn prepare_upsert(
    service: &str,
    account: &str,
    secret: &[u8],
    require_biometry: bool,
) -> anyhow::Result<PreparedUpsert> {
    let service = cf_string(service)?;
    let account = cf_string(account)?;
    let secret = cf_data(secret)?;
    let access = if require_biometry {
        Some(create_access_control()?)
    } else {
        None
    };
    let query = cf_dict(&[
        (kSecClass, kSecClassGenericPassword),
        (kSecAttrService, service.as_ptr()),
        (kSecAttrAccount, account.as_ptr()),
        (kSecUseDataProtectionKeychain, kCFBooleanTrue),
    ])?;
    let policy_pair = match access.as_ref() {
        Some(access) => (kSecAttrAccessControl, access.as_ptr()),
        None => (
            kSecAttrAccessible,
            kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        ),
    };
    let update_attributes = cf_dict(&[(kSecValueData, secret.as_ptr()), policy_pair])?;
    let add_attributes = cf_dict(&[
        (kSecClass, kSecClassGenericPassword),
        (kSecAttrService, service.as_ptr()),
        (kSecAttrAccount, account.as_ptr()),
        (kSecValueData, secret.as_ptr()),
        (kSecUseDataProtectionKeychain, kCFBooleanTrue),
        policy_pair,
    ])?;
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
    let service = cf_string(service)?;
    let account = cf_string(account)?;
    let query = cf_dict(&[
        (kSecClass, kSecClassGenericPassword),
        (kSecAttrService, service.as_ptr()),
        (kSecAttrAccount, account.as_ptr()),
        (kSecUseDataProtectionKeychain, kCFBooleanTrue),
    ])?;
    let status = unsafe { SecItemDelete(query.as_ptr()) };
    if status != ERR_SEC_SUCCESS && status != ERR_SEC_ITEM_NOT_FOUND {
        anyhow::bail!("keychain delete failed ({status})");
    }
    Ok(())
}

unsafe fn create_access_control() -> anyhow::Result<CfRef> {
    let protection = kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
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
    CfRef::new(access).map_err(|_| anyhow::anyhow!("keychain access control is unavailable"))
}

unsafe fn cf_string(text: &str) -> anyhow::Result<CfRef> {
    let cstring = CString::new(text).map_err(|_| anyhow::anyhow!("invalid keychain label"))?;
    let ptr =
        unsafe { CFStringCreateWithCString(std::ptr::null(), cstring.as_ptr(), CF_STRING_UTF8) };
    CfRef::new(ptr).map_err(|_| anyhow::anyhow!("failed to create a keychain string"))
}

unsafe fn cf_data(bytes: &[u8]) -> anyhow::Result<CfRef> {
    let len = isize::try_from(bytes.len()).map_err(|_| anyhow::anyhow!("secret is too large"))?;
    let ptr = unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), len) };
    CfRef::new(ptr).map_err(|_| anyhow::anyhow!("failed to create keychain data"))
}

unsafe fn cf_dict(pairs: &[(*const c_void, *const c_void)]) -> anyhow::Result<CfRef> {
    let keys: Vec<*const c_void> = pairs.iter().map(|pair| pair.0).collect();
    let values: Vec<*const c_void> = pairs.iter().map(|pair| pair.1).collect();
    let len = isize::try_from(pairs.len()).expect("keychain query fits in isize");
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
    CfRef::new(ptr).map_err(|_| anyhow::anyhow!("failed to create a keychain query"))
}
