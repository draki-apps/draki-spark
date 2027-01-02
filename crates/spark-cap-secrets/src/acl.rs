/// `kSecAccessControlUserPresence`.
pub const SEC_ACCESS_USER_PRESENCE: usize = 1 << 0;
/// `kSecAccessControlBiometryCurrentSet`.
pub const SEC_ACCESS_BIOMETRY_CURRENT_SET: usize = 1 << 3;
/// `kSecAccessControlDevicePasscode`.
pub const SEC_ACCESS_DEVICE_PASSCODE: usize = 1 << 4;
/// `kSecAccessControlOr`.
pub const SEC_ACCESS_OR: usize = 1 << 14;

/// Touch ID / Face ID current set, or the device passcode.
#[must_use]
pub const fn biometric_or_passcode_flags() -> usize {
    SEC_ACCESS_BIOMETRY_CURRENT_SET | SEC_ACCESS_OR | SEC_ACCESS_DEVICE_PASSCODE
}

/// This platform has no keychain backend Spark can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

impl std::fmt::Display for Unsupported {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("unsupported")
    }
}

impl std::error::Error for Unsupported {}
