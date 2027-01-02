use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const NOTES_DIR_NAME: &str = "notes";
pub const NOTES_META_FILE: &str = ".notes-meta.json";
pub const SCRATCHPAD_NOTE_ID: &str = "scratchpad.md";
pub const NOTES_META_SCHEMA_VERSION: u32 = 1;
pub const TOMBSTONE_RETENTION_MS: i64 = 30 * 24 * 60 * 60 * 1_000;

/// Word, character, reading-time, and checklist metrics for a Markdown note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteStats {
    pub word_count: usize,
    pub char_count: usize,
    pub line_count: usize,
    pub reading_time_mins: u32,
    pub reading_time_secs: u64,
    pub open_tasks: usize,
    pub completed_tasks: usize,
}

impl NoteStats {
    pub fn total_tasks(&self) -> usize {
        self.open_tasks + self.completed_tasks
    }

    /// Formats checklist progress such as `"2/5 tasks"` when at least one task exists.
    pub fn tasks_label(&self) -> Option<String> {
        let total = self.total_tasks();
        if total == 0 {
            return None;
        }
        Some(format!("{}/{total} tasks", self.completed_tasks))
    }
}

/// Lightweight list row for launcher search and sidebar lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSummary {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub pinned_at_ms: Option<i64>,
    pub modified_ms: i64,
    pub created_ms: i64,
    pub stats: NoteStats,
    pub is_daily: bool,
    pub is_conflict: bool,
}

/// Full Markdown document loaded from `<config_dir>/notes/<id>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteDocument {
    pub id: String,
    pub title: String,
    pub content: String,
    pub sha256: String,
    pub tags: Vec<String>,
    pub pinned: bool,
    pub pinned_at_ms: Option<i64>,
    pub modified_ms: i64,
    pub created_ms: i64,
    pub stats: NoteStats,
    pub path: PathBuf,
}

impl NoteDocument {
    pub fn summary(&self, preview: String, is_daily: bool, is_conflict: bool) -> NoteSummary {
        NoteSummary {
            id: self.id.clone(),
            title: self.title.clone(),
            preview,
            tags: self.tags.clone(),
            pinned: self.pinned,
            pinned_at_ms: self.pinned_at_ms,
            modified_ms: self.modified_ms,
            created_ms: self.created_ms,
            stats: self.stats.clone(),
            is_daily,
            is_conflict,
        }
    }
}

/// LWW pin state so both pinning and unpinning converge cleanly across synced devices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotePinMeta {
    pub pinned: bool,
    pub updated_at_ms: i64,
}

/// Soft-delete tombstone preventing WebDAV pull/push from resurrecting deleted notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteTombstone {
    pub id: String,
    pub deleted_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sha256: Option<String>,
}

/// Recorded timestamps per note so sub-millisecond saves preserve deterministic recency order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRevisionMeta {
    pub sha256: String,
    pub modified_ms: i64,
    pub created_ms: i64,
}

/// On-disk metadata stored in `<config_dir>/notes/.notes-meta.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesMeta {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub pins: BTreeMap<String, NotePinMeta>,
    #[serde(default)]
    pub tombstones: BTreeMap<String, NoteTombstone>,
    #[serde(default)]
    pub revisions: BTreeMap<String, NoteRevisionMeta>,
}

fn default_schema_version() -> u32 {
    NOTES_META_SCHEMA_VERSION
}

impl Default for NotesMeta {
    fn default() -> Self {
        Self {
            schema_version: NOTES_META_SCHEMA_VERSION,
            pins: BTreeMap::new(),
            tombstones: BTreeMap::new(),
            revisions: BTreeMap::new(),
        }
    }
}

impl NotesMeta {
    /// Drops tombstones older than 30 days (`TOMBSTONE_RETENTION_MS`) relative to `now_ms`.
    pub fn prune_expired_tombstones(&mut self, now_ms: i64) -> bool {
        let before = self.tombstones.len();
        self.tombstones.retain(|_, stone| {
            now_ms.saturating_sub(stone.deleted_at_ms) <= TOMBSTONE_RETENTION_MS
        });
        self.tombstones.len() != before
    }

    pub fn is_pinned(&self, id: &str) -> Option<i64> {
        self.pins
            .get(id)
            .filter(|meta| meta.pinned)
            .map(|meta| meta.updated_at_ms)
    }

    /// Strips malformed note keys from deserialized metadata so corrupt or tampered
    /// entries cannot poison store invariants.
    pub(super) fn sanitize(&mut self) {
        self.schema_version = NOTES_META_SCHEMA_VERSION;
        self.pins
            .retain(|id, _| super::validate::validate_note_filename(id).is_ok());
        self.revisions
            .retain(|id, _| super::validate::validate_note_filename(id).is_ok());
        self.tombstones.retain(|id, stone| {
            let valid = super::validate::validate_note_filename(id).is_ok();
            if valid && stone.id != *id {
                stone.id.clone_from(id);
            }
            valid
        });
    }
}
