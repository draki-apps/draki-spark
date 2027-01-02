use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, bail};

use super::io::{
    atomic_write_note_bytes, ensure_notes_dir_not_symlink, read_regular_utf8, unix_now_ms,
};
use super::markdown::extract_title_and_preview;
use super::model::{
    NOTES_DIR_NAME, NOTES_META_FILE, NoteDocument, NotePinMeta, NoteRevisionMeta, NoteSummary,
    NoteTombstone, NotesMeta, SCRATCHPAD_NOTE_ID,
};
use super::search::filter_and_sort_summaries;
use super::validate::{
    is_conflict_note_filename, slugify_note_stem, validate_daily_date_ymd, validate_note_filename,
};

/// Thread-safe native Markdown Quick Notes store backed by `<config_dir>/notes/*.md`.
pub struct NotesStore {
    pub(super) notes_dir: PathBuf,
    pub(super) guard: Mutex<i64>,
}

impl NotesStore {
    pub fn new(config_dir: impl AsRef<Path>) -> Self {
        Self::with_notes_dir(config_dir.as_ref().join(NOTES_DIR_NAME))
    }

    pub fn with_notes_dir(notes_dir: impl AsRef<Path>) -> Self {
        Self {
            notes_dir: notes_dir.as_ref().to_path_buf(),
            guard: Mutex::new(0),
        }
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes_dir
    }

    pub fn meta_path(&self) -> PathBuf {
        self.notes_dir.join(NOTES_META_FILE)
    }

    pub(super) fn lock_clock(&self) -> MutexGuard<'_, i64> {
        self.guard.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns `(regular_note_count, conflict_note_count)` without parsing full note bodies.
    /// Rejects symlinked notes directories and symlinked note entries.
    pub fn note_counts(&self) -> (usize, usize) {
        if ensure_notes_dir_not_symlink(&self.notes_dir).is_err() {
            return (0, 0);
        }
        let Ok(entries) = fs::read_dir(&self.notes_dir) else {
            return (0, 0);
        };
        let mut regular = 0_usize;
        let mut conflicts = 0_usize;
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };
            if validate_note_filename(&name).is_err() {
                continue;
            }
            if is_conflict_note_filename(&name) {
                conflicts += 1;
            } else {
                regular += 1;
            }
        }
        (regular, conflicts)
    }

    pub fn load_meta(&self) -> anyhow::Result<NotesMeta> {
        let _clock = self.lock_clock();
        self.load_meta_unlocked()
    }

    /// Lists notes sorted by pinned first, then fuzzy match score (if `filter_query` is present),
    /// then `modified_ms` descending.
    pub fn list_notes(
        &self,
        filter_query: Option<&str>,
        tag_filter: Option<&str>,
    ) -> anyhow::Result<Vec<NoteSummary>> {
        let summaries = {
            let _clock = self.lock_clock();
            self.collect_all_summaries_unlocked()?
        };
        Ok(filter_and_sort_summaries(
            summaries,
            filter_query,
            tag_filter,
        ))
    }

    pub fn get_note(&self, id: &str) -> anyhow::Result<NoteDocument> {
        validate_note_filename(id)?;
        let _clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let meta = self.load_meta_unlocked()?;
        self.read_document_unlocked(id, &meta)?
            .with_context(|| format!("note `{id}` was not found"))
    }

    /// Creates a new `.md` note with a safe disambiguated filename (`<slug>.md`, `<slug>-2.md`, …).
    pub fn create_note(&self, title_opt: Option<&str>, body: &str) -> anyhow::Result<NoteDocument> {
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        let now_ms = next_monotonic_ms(&mut clock);
        let trimmed_title = title_opt.map(str::trim).filter(|t| !t.is_empty());
        let derived_body_seed = if trimmed_title.is_none() {
            extract_title_and_preview("", body).0
        } else {
            String::new()
        };
        let stem_seed = trimmed_title.unwrap_or(derived_body_seed.as_str());
        let base_stem = slugify_note_stem(stem_seed, now_ms);
        let id = self.unique_note_id_unlocked(&base_stem)?;

        let content = match trimmed_title {
            Some(title) if body.is_empty() => format!("# {title}\n\n"),
            Some(title) if !body.trim_start().starts_with("# ") => {
                format!("# {title}\n\n{body}")
            }
            _ => body.to_string(),
        };
        let doc =
            self.write_note_with_meta_unlocked(&mut meta, &id, &content, now_ms, Some(now_ms))?;
        *clock = (*clock).max(doc.modified_ms);
        Ok(doc)
    }

    /// Opens `<notes_dir>/YYYY-MM-DD.md` if it exists, or initializes it with a clean heading.
    pub fn create_or_open_daily_note(&self, date_ymd: &str) -> anyhow::Result<NoteDocument> {
        let trimmed = date_ymd.trim();
        validate_daily_date_ymd(trimmed)?;
        let id = format!("{trimmed}.md");
        validate_note_filename(&id)?;
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        if let Some(existing) = self.read_document_unlocked(&id, &meta)? {
            return Ok(existing);
        }
        let now_ms = next_monotonic_ms(&mut clock);
        let template = format!("# {trimmed}\n\n");
        let doc =
            self.write_note_with_meta_unlocked(&mut meta, &id, &template, now_ms, Some(now_ms))?;
        *clock = (*clock).max(doc.modified_ms);
        Ok(doc)
    }

    /// Appends a timestamped entry to `scratchpad.md`, creating it if absent.
    pub fn append_to_scratchpad(
        &self,
        text: &str,
        timestamp: &str,
    ) -> anyhow::Result<NoteDocument> {
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        let now_ms = next_monotonic_ms(&mut clock);
        let existing =
            read_regular_utf8(&self.notes_dir.join(SCRATCHPAD_NOTE_ID), SCRATCHPAD_NOTE_ID)?;
        let (mut buf, created_opt) = match existing {
            Some((current, _, created_ms)) => (current, Some(created_ms)),
            None => ("# Scratchpad\n".to_string(), Some(now_ms)),
        };
        if !buf.is_empty() && !buf.ends_with('\n') {
            buf.push('\n');
        }
        if !buf.ends_with("\n\n") {
            buf.push('\n');
        }
        let stamp = timestamp.trim();
        if !stamp.is_empty() {
            buf.push_str("## ");
            buf.push_str(stamp);
            buf.push('\n');
        }
        buf.push_str(text.trim_end_matches(['\r', '\n']));
        buf.push('\n');
        let doc = self.write_note_with_meta_unlocked(
            &mut meta,
            SCRATCHPAD_NOTE_ID,
            &buf,
            now_ms,
            created_opt,
        )?;
        *clock = (*clock).max(doc.modified_ms);
        Ok(doc)
    }

    /// Auto-save friendly atomic note persistence (`0600` on Unix).
    pub fn save_note(&self, id: &str, content: &str) -> anyhow::Result<NoteDocument> {
        validate_note_filename(id)?;
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        let path = self.notes_dir.join(id);
        let existing_raw = read_regular_utf8(&path, id)?;
        if let Some((ref existing_text, fs_modified_ms, fs_created_ms)) = existing_raw
            && existing_text == content
        {
            return Ok(self.build_document_from_raw(
                id,
                existing_text.clone(),
                fs_modified_ms,
                fs_created_ms,
                &meta,
            ));
        }
        let prior_created = meta
            .revisions
            .get(id)
            .map(|rev| rev.created_ms)
            .or_else(|| existing_raw.map(|(_, _, fs_created)| fs_created));
        let now_ms = next_monotonic_ms(&mut clock);
        let doc =
            self.write_note_with_meta_unlocked(&mut meta, id, content, now_ms, prior_created)?;
        *clock = (*clock).max(doc.modified_ms);
        Ok(doc)
    }

    /// Renames `old_id` to `new_id`, preserving pin state and recording a tombstone for `old_id`.
    pub fn rename_note(&self, old_id: &str, new_id: &str) -> anyhow::Result<NoteDocument> {
        validate_note_filename(old_id)?;
        validate_note_filename(new_id)?;
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        let old_doc = self
            .read_document_unlocked(old_id, &meta)?
            .with_context(|| format!("note `{old_id}` was not found"))?;
        if old_id == new_id {
            return Ok(old_doc);
        }
        let new_path = self.notes_dir.join(new_id);
        if fs::symlink_metadata(&new_path).is_ok() {
            bail!("cannot rename `{old_id}` to `{new_id}`: destination already exists");
        }
        let now_ms = next_monotonic_ms(&mut clock);
        atomic_write_note_bytes(&new_path, old_doc.content.as_bytes())?;
        fs::remove_file(self.notes_dir.join(old_id))
            .with_context(|| format!("remove old note `{old_id}` after rename"))?;

        if let Some(pin) = meta.pins.remove(old_id) {
            meta.pins.insert(
                new_id.to_string(),
                NotePinMeta {
                    pinned: pin.pinned,
                    updated_at_ms: now_ms,
                },
            );
        }
        meta.revisions.remove(old_id);
        meta.revisions.insert(
            new_id.to_string(),
            NoteRevisionMeta {
                sha256: old_doc.sha256.clone(),
                modified_ms: now_ms,
                created_ms: old_doc.created_ms,
            },
        );
        meta.tombstones.remove(new_id);
        meta.tombstones.insert(
            old_id.to_string(),
            NoteTombstone {
                id: old_id.to_string(),
                deleted_at_ms: now_ms,
                last_sha256: None,
            },
        );
        meta.prune_expired_tombstones(now_ms);
        self.save_meta_unlocked(&meta)?;
        let pinned_at_ms = meta.is_pinned(new_id);
        Ok(NoteDocument {
            id: new_id.to_string(),
            title: extract_title_and_preview(new_id, &old_doc.content).0,
            content: old_doc.content,
            sha256: old_doc.sha256,
            tags: old_doc.tags,
            pinned: pinned_at_ms.is_some(),
            pinned_at_ms,
            modified_ms: now_ms,
            created_ms: old_doc.created_ms,
            stats: old_doc.stats,
            path: new_path,
        })
    }

    /// Toggles pinned status for `id` and returns the new `pinned` state (`true` if now pinned).
    pub fn toggle_pin(&self, id: &str) -> anyhow::Result<bool> {
        validate_note_filename(id)?;
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        if read_regular_utf8(&self.notes_dir.join(id), id)?.is_none() {
            bail!("note `{id}` was not found");
        }
        let now_ms = next_monotonic_ms(&mut clock);
        let next_pinned = meta.is_pinned(id).is_none();
        meta.pins.insert(
            id.to_string(),
            NotePinMeta {
                pinned: next_pinned,
                updated_at_ms: now_ms,
            },
        );
        self.save_meta_unlocked(&meta)?;
        Ok(next_pinned)
    }

    /// Deletes `<notes_dir>/<id>` and records a soft-delete tombstone in `.notes-meta.json`.
    pub fn delete_note(&self, id: &str) -> anyhow::Result<()> {
        validate_note_filename(id)?;
        let mut clock = self.lock_clock();
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut meta = self.load_meta_unlocked()?;
        let existing = self
            .read_document_unlocked(id, &meta)?
            .with_context(|| format!("note `{id}` was not found"))?;
        let now_ms = next_monotonic_ms(&mut clock);
        fs::remove_file(self.notes_dir.join(id)).with_context(|| format!("delete note `{id}`"))?;
        meta.pins.insert(
            id.to_string(),
            NotePinMeta {
                pinned: false,
                updated_at_ms: now_ms,
            },
        );
        meta.revisions.remove(id);
        meta.tombstones.insert(
            id.to_string(),
            NoteTombstone {
                id: id.to_string(),
                deleted_at_ms: now_ms,
                last_sha256: Some(existing.sha256),
            },
        );
        meta.prune_expired_tombstones(now_ms);
        self.save_meta_unlocked(&meta)
    }
}

fn next_monotonic_ms(last: &mut i64) -> i64 {
    let now = unix_now_ms();
    let next = if now > *last { now } else { *last + 1 };
    *last = next;
    next
}
