use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::fsutil::reject_if_symlink;
use super::notes_io::{
    backup_existing_notes, inspect_notes_dir, load_notes_meta, read_local_notes,
    validate_remote_bundle,
};
use super::state::SyncedNoteBase;
use crate::notes::NoteRevisionMeta;
use crate::notes::{
    NOTES_DIR_NAME, NotePinMeta, NoteTombstone, NotesMeta, NotesStore, atomic_write_note_bytes,
    format_conflict_filename, sha256_hex, validate_note_filename,
};

/// One Markdown note captured inside a WebDAV [`super::ConfigSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedNoteEntry {
    pub content: String,
    pub sha256: String,
    pub modified_ms: i64,
    #[serde(default)]
    pub created_ms: i64,
}

/// Complete Quick Notes payload (`notes/*.md` + `.notes-meta.json`) inside `ConfigSnapshot`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedNotesBundle {
    #[serde(default)]
    pub files: BTreeMap<String, SyncedNoteEntry>,
    #[serde(default)]
    pub meta: NotesMeta,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct NotesMergeReport {
    pub(super) note_count: usize,
    pub(super) conflict_count: usize,
    pub(super) conflict_files: Vec<String>,
}

struct MergeWorkspace {
    notes_dir: PathBuf,
    local_files: BTreeMap<String, SyncedNoteEntry>,
    next_base: BTreeMap<String, SyncedNoteBase>,
    revisions: BTreeMap<String, NoteRevisionMeta>,
}

impl MergeWorkspace {
    fn record_live(&mut self, id: &str, sha256: &str, modified_ms: i64, created_ms: i64) {
        self.next_base.insert(
            id.to_string(),
            SyncedNoteBase {
                sha256: sha256.to_string(),
                modified_ms,
            },
        );
        self.revisions.insert(
            id.to_string(),
            NoteRevisionMeta {
                sha256: sha256.to_string(),
                modified_ms,
                created_ms,
            },
        );
    }

    fn write_remote(
        &mut self,
        id: &str,
        remote: &SyncedNoteEntry,
        remote_sha: &str,
    ) -> anyhow::Result<()> {
        atomic_write_note_bytes(&self.notes_dir.join(id), remote.content.as_bytes())?;
        let created_ms = if remote.created_ms > 0 {
            remote.created_ms
        } else {
            remote.modified_ms
        };
        self.local_files.insert(
            id.to_string(),
            SyncedNoteEntry {
                content: remote.content.clone(),
                sha256: remote_sha.to_string(),
                modified_ms: remote.modified_ms,
                created_ms,
            },
        );
        self.record_live(id, remote_sha, remote.modified_ms, created_ms);
        Ok(())
    }

    fn save_conflict_copy(
        &mut self,
        id: &str,
        remote: &SyncedNoteEntry,
        remote_sha: &str,
        remote_files: &BTreeMap<String, SyncedNoteEntry>,
        now_ms: i64,
    ) -> anyhow::Result<Option<String>> {
        let stem_prefix = conflict_stem_prefix(id);
        if self.local_files.iter().any(|(existing_id, entry)| {
            existing_id.starts_with(&stem_prefix) && entry.sha256 == remote_sha
        }) {
            return Ok(None);
        }
        let stamp_ms = if remote.modified_ms > 0 {
            remote.modified_ms
        } else {
            now_ms
        };
        let mut chosen = format_conflict_filename(id, stamp_ms, None);
        let mut suffix = 2_u32;
        while self.local_files.contains_key(&chosen)
            || remote_files.contains_key(&chosen)
            || fs::symlink_metadata(self.notes_dir.join(&chosen)).is_ok()
        {
            chosen = format_conflict_filename(id, stamp_ms, Some(suffix));
            suffix = suffix
                .checked_add(1)
                .context("too many colliding conflict copies")?;
        }
        validate_note_filename(&chosen)?;
        self.write_remote(&chosen, remote, remote_sha)?;
        Ok(Some(chosen))
    }
}

fn conflict_stem_prefix(id: &str) -> String {
    let probe = format_conflict_filename(id, 0, None);
    let cut = probe
        .find(".conflict-")
        .map_or(probe.len(), |idx| idx + ".conflict-".len());
    probe[..cut].to_owned()
}

/// Non-destructively merges a remote Quick Notes bundle into `<config_dir>/notes/`.
pub(super) fn merge_notes_bundle_to_local(
    config_dir: &Path,
    remote_bundle: &SyncedNotesBundle,
    base_notes: &BTreeMap<String, SyncedNoteBase>,
    now_ms: i64,
) -> anyhow::Result<(NotesMergeReport, BTreeMap<String, SyncedNoteBase>)> {
    validate_remote_bundle(remote_bundle)?;
    let has_notes_dir = inspect_notes_dir(config_dir)?;

    let notes_dir = config_dir.join(NOTES_DIR_NAME);
    let mut local_meta = if has_notes_dir {
        load_notes_meta(&notes_dir)?
    } else {
        NotesMeta::default()
    };
    local_meta.prune_expired_tombstones(now_ms);
    let mut remote_meta = remote_bundle.meta.clone();
    remote_meta.prune_expired_tombstones(now_ms);

    let local_files = if has_notes_dir {
        read_local_notes(&notes_dir, &local_meta)?
    } else {
        BTreeMap::new()
    };
    backup_existing_notes(config_dir, &notes_dir, &local_files)?;

    let mut merged_tombstones = merge_tombstones(&local_meta.tombstones, &remote_meta.tombstones);
    let mut ws = MergeWorkspace {
        notes_dir: notes_dir.clone(),
        local_files,
        next_base: BTreeMap::new(),
        revisions: local_meta.revisions.clone(),
    };
    let mut conflict_files = Vec::new();

    let all_ids: BTreeSet<String> = ws
        .local_files
        .keys()
        .chain(remote_bundle.files.keys())
        .cloned()
        .collect();

    for id in all_ids {
        match (
            ws.local_files.get(&id).cloned(),
            remote_bundle.files.get(&id),
        ) {
            (Some(local), Some(remote)) => {
                let remote_sha = sha256_hex(remote.content.as_bytes());
                merged_tombstones.remove(&id);
                if local.sha256 == remote_sha {
                    ws.record_live(
                        &id,
                        &local.sha256,
                        local.modified_ms.max(remote.modified_ms),
                        local.created_ms,
                    );
                } else if base_notes
                    .get(&id)
                    .is_some_and(|b| b.sha256 == local.sha256)
                {
                    ws.write_remote(&id, remote, &remote_sha)?;
                } else if base_notes.get(&id).is_some_and(|b| b.sha256 == remote_sha) {
                    ws.record_live(&id, &local.sha256, local.modified_ms, local.created_ms);
                } else {
                    ws.record_live(&id, &local.sha256, local.modified_ms, local.created_ms);
                    if let Some(conflict_id) = ws.save_conflict_copy(
                        &id,
                        remote,
                        &remote_sha,
                        &remote_bundle.files,
                        now_ms,
                    )? {
                        conflict_files.push(conflict_id);
                    }
                }
            }
            (None, Some(remote)) => {
                let remote_sha = sha256_hex(remote.content.as_bytes());
                let keep_deleted = local_meta.tombstones.get(&id).is_some_and(|stone| {
                    remote.modified_ms <= stone.deleted_at_ms
                        || stone.last_sha256.as_deref() == Some(remote_sha.as_str())
                });
                if !keep_deleted {
                    ws.write_remote(&id, remote, &remote_sha)?;
                    merged_tombstones.remove(&id);
                }
            }
            (Some(local), None) => {
                if let Some(stone) = remote_meta.tombstones.get(&id) {
                    let changed_from_base = base_notes.get(&id).map_or_else(
                        || stone.last_sha256.as_deref() != Some(local.sha256.as_str()),
                        |base| base.sha256 != local.sha256,
                    );
                    if local.modified_ms > stone.deleted_at_ms && changed_from_base {
                        merged_tombstones.remove(&id);
                        ws.record_live(&id, &local.sha256, local.modified_ms, local.created_ms);
                    } else {
                        let path = notes_dir.join(&id);
                        if fs::symlink_metadata(&path).is_ok() {
                            reject_if_symlink(&path, &id)?;
                            fs::remove_file(&path)
                                .with_context(|| format!("apply tombstone delete for {id}"))?;
                        }
                        ws.local_files.remove(&id);
                        ws.revisions.remove(&id);
                    }
                } else {
                    ws.record_live(&id, &local.sha256, local.modified_ms, local.created_ms);
                }
            }
            (None, None) => {}
        }
    }

    let mut final_meta = NotesMeta {
        schema_version: local_meta.schema_version.max(remote_meta.schema_version),
        pins: merge_pins(&local_meta.pins, &remote_meta.pins),
        tombstones: merged_tombstones,
        revisions: ws.revisions,
    };
    final_meta.prune_expired_tombstones(now_ms);
    if notes_dir.exists()
        || !final_meta.pins.is_empty()
        || !final_meta.tombstones.is_empty()
        || !ws.local_files.is_empty()
    {
        NotesStore::new(config_dir).save_meta_unlocked(&final_meta)?;
    }

    let report = NotesMergeReport {
        note_count: ws.local_files.len(),
        conflict_count: conflict_files.len(),
        conflict_files,
    };
    Ok((report, ws.next_base))
}

fn merge_pins(
    local: &BTreeMap<String, NotePinMeta>,
    remote: &BTreeMap<String, NotePinMeta>,
) -> BTreeMap<String, NotePinMeta> {
    let mut merged = local.clone();
    for (id, remote_pin) in remote {
        if merged
            .get(id)
            .is_none_or(|local_pin| remote_pin.updated_at_ms >= local_pin.updated_at_ms)
        {
            merged.insert(id.clone(), remote_pin.clone());
        }
    }
    merged
}

fn merge_tombstones(
    local: &BTreeMap<String, NoteTombstone>,
    remote: &BTreeMap<String, NoteTombstone>,
) -> BTreeMap<String, NoteTombstone> {
    let mut merged = local.clone();
    for (id, remote_stone) in remote {
        if merged
            .get(id)
            .is_none_or(|local_stone| remote_stone.deleted_at_ms >= local_stone.deleted_at_ms)
        {
            merged.insert(id.clone(), remote_stone.clone());
        }
    }
    merged
}
