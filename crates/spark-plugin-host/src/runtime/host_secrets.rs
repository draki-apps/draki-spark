use spark_cap_secrets::SecretStore;

use super::StoreState;

impl StoreState {
    pub(super) fn read_secret(&self, account: &str) -> Result<Option<String>, String> {
        self.require_cap("secrets")?;
        let bytes = SecretStore::new()
            .get_secret(&secret_service(&self.plugin_id), account)
            .map_err(|err| err.to_string())?;
        bytes
            .map(|bytes| String::from_utf8(bytes).map_err(|err| err.to_string()))
            .transpose()
    }

    pub(super) fn write_secret(
        &self,
        account: &str,
        value: &str,
        biometric: bool,
    ) -> Result<(), String> {
        self.require_cap("secrets")?;
        SecretStore::new()
            .set_secret(
                &secret_service(&self.plugin_id),
                account,
                value.as_bytes(),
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

pub(super) fn secret_service(plugin_id: &str) -> String {
    if plugin_id == "totp-vault" {
        "dev.draki.spark.totp".to_string()
    } else {
        format!("dev.draki.spark.plugin.{plugin_id}")
    }
}
