use spark_cap_secrets::{SecretBytes, SecretStore};

use super::StoreState;

impl StoreState {
    pub(super) fn read_secret(&self, account: &str) -> Result<Option<String>, String> {
        self.require_cap("secrets")?;
        let service = secret_service(&self.plugin_id);
        let bytes = SecretStore::new()
            .get_secret_with_legacy(&service, legacy_secret_service(&self.plugin_id), account)
            .map_err(|err| err.to_string())?;
        bytes.as_ref().map(decode_secret_utf8).transpose()
    }

    pub(super) fn write_secret(
        &self,
        account: &str,
        value: &str,
        biometric: bool,
    ) -> Result<(), String> {
        self.require_cap("secrets")?;
        let mut scratch = SecretBytes::new(value.as_bytes().to_vec());
        SecretStore::new()
            .set_secret(
                &secret_service(&self.plugin_id),
                account,
                scratch.as_mut_slice(),
                biometric,
            )
            .map_err(|err| err.to_string())
    }

    pub(super) fn delete_secret(&self, account: &str) -> Result<(), String> {
        self.require_cap("secrets")?;
        SecretStore::new()
            .delete_secret(&secret_service(&self.plugin_id), account)
            .map_err(|err| err.to_string())
    }
}

fn decode_secret_utf8(bytes: &SecretBytes) -> Result<String, String> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| "secret is not valid UTF-8".to_string())
}

pub(super) fn secret_service(plugin_id: &str) -> String {
    format!("dev.draki.spark.plugin.{plugin_id}")
}

/// Deprecated pre-namespace service. Reads of totp-vault copy this forward once.
pub(super) fn legacy_secret_service(plugin_id: &str) -> Option<&'static str> {
    match plugin_id {
        "totp-vault" => Some("dev.draki.spark.totp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_secret_utf8_never_leaks_invalid_bytes_in_error() {
        let valid = SecretBytes::new(b"hunter2".to_vec());
        assert_eq!(decode_secret_utf8(&valid).unwrap(), "hunter2");

        let non_utf8 = SecretBytes::new(vec![0xff, 0xfe, b's', b'e', b'c', b'r', b'e', b't']);
        let err = decode_secret_utf8(&non_utf8).unwrap_err();
        assert_eq!(err, "secret is not valid UTF-8");
    }
}
