//! WebDAV sync for portable Spark settings.
//!
//! Only the JSON files in [`SYNCABLE_CONFIG_FILES`] are bundled. `webdav.json`,
//! SQLite databases, screenshots, and plugin secret stores are never uploaded
//! or restored. Missing allowlisted files are skipped. A present allowlisted
//! file that is not valid JSON is a hard error: a partial snapshot must not
//! replace a good remote copy.
//!
//! `enabled` and `auto_sync` are preferences for the app. Manual push and pull
//! do not consult them.

mod client;
mod config;
mod dav;
mod fsutil;
mod http;
mod snapshot;

#[cfg(test)]
mod tests;

pub use client::{
    WebDavClient, pull_and_record, pull_and_record_with_secrets, push_and_record,
    push_and_record_with_secrets,
};
pub use config::{
    DEFAULT_REMOTE_PATH, MemoryWebDavSecretStore, SCHEMA_VERSION, SYNCABLE_CONFIG_FILES,
    WEBDAV_CONFIG_FILE, WEBDAV_SECRET_ACCOUNT, WEBDAV_SECRET_SERVICE, WebDavConfig,
    WebDavSecretStore, is_syncable_config_file, normalize_server_url,
    normalize_server_url_with_policy, remote_file_url, remote_file_url_with_policy,
    validate_syncable_filename,
};
pub use dav::{ConnectionReport, SyncOutcome};
pub use http::is_loopback_or_private_lan_host;
pub use snapshot::{ConfigSnapshot, apply_snapshot_to_local, collect_local_snapshot};
