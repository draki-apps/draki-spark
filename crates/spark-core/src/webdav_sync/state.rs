use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::fsutil::{atomic_write, encode_pretty};
use super::notes_sync::SyncedNotesBundle;

pub const WEBDAV_STATE_FILE: &str = "webdav_state.json";

/// Last mutually synchronized content digest for three-way Quick Notes conflict detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedNoteBase {
    pub sha256: String,
    pub modified_ms: i64,
}

/// Local-only optimistic concurrency and three-way merge state stored in `webdav_state.json`.
///
/// Never included in [`super::SYNCABLE_CONFIG_FILES`] and never uploaded to WebDAV.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebDavSyncState {
    #[serde(default)]
    pub last_etag: Option<String>,
    #[serde(default)]
    pub last_sync_ms: Option<i64>,
    #[serde(default)]
    pub last_conflict_count: usize,
    #[serde(default)]
    pub synced_notes: BTreeMap<String, SyncedNoteBase>,
}

impl WebDavSyncState {
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(WEBDAV_STATE_FILE);
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Self::default();
        }
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        let bytes = encode_pretty(self).context("encode webdav_state.json")?;
        atomic_write(&config_dir.join(WEBDAV_STATE_FILE), &bytes, true)
            .context("save webdav_state.json")
    }

    pub fn record_bundle_notes(&mut self, bundle: Option<&SyncedNotesBundle>) {
        self.synced_notes.clear();
        let Some(bundle) = bundle else {
            return;
        };
        for (id, entry) in &bundle.files {
            self.synced_notes.insert(
                id.clone(),
                SyncedNoteBase {
                    sha256: entry.sha256.clone(),
                    modified_ms: entry.modified_ms,
                },
            );
        }
    }
}
