//! OS permission cards for Settings → Permissions.
//!
//! Status probes never raise a system dialog. Granting is an explicit user action.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsPermissionView {
    pub id: String,
    pub title_en: String,
    pub title_zh: String,
    pub description_en: String,
    pub description_zh: String,
    pub features_en: String,
    pub features_zh: String,
    pub status: String,
}

pub fn list_os_permissions() -> Vec<OsPermissionView> {
    refresh_permissions()
}

pub fn refresh_permissions() -> Vec<OsPermissionView> {
    spark_core::invalidate_os_permission_cache();
    let consumers = super::install().hub.os_permission_consumers();
    spark_core::probe_os_permissions_with_consumers(&consumers)
        .into_iter()
        .map(|card| OsPermissionView {
            id: card.id,
            title_en: card.title_en,
            title_zh: card.title_zh,
            description_en: card.description_en,
            description_zh: card.description_zh,
            features_en: card.features_en,
            features_zh: card.features_zh,
            status: card.status.as_str().to_string(),
        })
        .collect()
}

pub fn request_os_permission(id: &str) -> Result<String, String> {
    spark_core::request_os_permission(id).map_err(|err| err.to_string())
}
