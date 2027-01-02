//! WebDAV sync for portable Spark settings and Quick Notes (`notes/*.md`).
//!
//! Only the JSON files in [`SYNCABLE_CONFIG_FILES`] plus Quick Notes (when
//! `sync_notes` is enabled) are bundled. `webdav.json`, `webdav_state.json`,
//! SQLite databases, screenshots, and plugin secret stores are never uploaded
//! or restored. Missing allowlisted files are skipped. A present allowlisted
//! file that is not valid JSON is a hard error: a partial snapshot must not
//! replace a good remote copy.

mod auto_sync;
mod client;
mod config;
mod dav;
mod endpoint;
mod fsutil;
mod http;
mod notes_io;
mod notes_sync;
mod snapshot;
mod state;

#[cfg(test)]
mod tests;

pub use auto_sync::{AutoSyncCoordinator, DEFAULT_PUSH_DEBOUNCE_MS};
pub use client::{
    WebDavClient, pull_and_record, pull_and_record_with_secrets, push_and_record,
    push_and_record_with_secrets,
};
pub use config::{
    DEFAULT_REMOTE_PATH, DEFAULT_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS,
    MIN_SYNC_INTERVAL_SECS, MemoryWebDavSecretStore, SCHEMA_VERSION, SYNCABLE_CONFIG_FILES,
    WEBDAV_CONFIG_FILE, WEBDAV_SECRET_ACCOUNT, WEBDAV_SECRET_SERVICE, WebDavConfig,
    WebDavSecretStore, clamp_sync_interval_secs, is_syncable_config_file,
    validate_syncable_filename,
};
pub use dav::{ConnectionReport, SyncOutcome};
pub use endpoint::{
    normalize_server_url, normalize_server_url_with_policy, remote_file_url,
    remote_file_url_with_policy,
};
pub use http::is_loopback_or_private_lan_host;
pub use notes_sync::{SyncedNoteEntry, SyncedNotesBundle};
pub use snapshot::{ConfigSnapshot, apply_snapshot_to_local, collect_local_snapshot};
pub use state::{SyncedNoteBase, WEBDAV_STATE_FILE, WebDavSyncState};
