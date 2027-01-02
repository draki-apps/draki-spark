use std::fs;
use std::io::ErrorKind;
use std::time::UNIX_EPOCH;

use anyhow::{Context, bail};

use super::io::{
    MAX_NOTE_FILE_BYTES, atomic_write_note_bytes, ensure_notes_dir_not_symlink, read_regular_utf8,
};
use super::markdown::{compute_stats, extract_tags, extract_title_and_preview};
use super::model::{NOTES_META_FILE, NoteDocument, NoteRevisionMeta, NoteSummary, NotesMeta};
use super::sha256::sha256_hex;
use super::store::NotesStore;
use super::validate::{is_conflict_note_filename, is_daily_note_filename, validate_note_filename};

impl NotesStore {
    pub(super) fn collect_all_summaries_unlocked(&self) -> anyhow::Result<Vec<NoteSummary>> {
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let entries = match fs::read_dir(&self.notes_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err).context("read notes directory"),
        };
        let meta = self.load_meta_unlocked()?;
        let mut summaries = Vec::new();
        for entry in entries {
            let entry = entry.context("read notes directory entry")?;
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || !ft.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };
            if name.starts_with('.') || !name.ends_with(".md") {
                continue;
            }
            if validate_note_filename(&name).is_err() {
                continue;
            }
            let Ok(Some(summary)) = self.read_summary_unlocked(&name, &meta) else {
                continue;
            };
            summaries.push(summary);
        }
        Ok(summaries)
    }

    fn read_summary_unlocked(
        &self,
        id: &str,
        meta: &NotesMeta,
    ) -> anyhow::Result<Option<NoteSummary>> {
        let path = self.notes_dir.join(id);
        let Some((content, fs_modified_ms, fs_created_ms)) = read_regular_utf8(&path, id)? else {
            return Ok(None);
        };
        let sha256 = sha256_hex(content.as_bytes());
        let (modified_ms, created_ms) =
            resolve_timestamps(meta, id, &sha256, fs_modified_ms, fs_created_ms);
        let (title, preview) = extract_title_and_preview(id, &content);
        let tags = extract_tags(&content);
        let stats = compute_stats(&content);
        let pinned_at_ms = meta.is_pinned(id);
        Ok(Some(NoteSummary {
            id: id.to_string(),
            title,
            preview,
            tags,
            pinned: pinned_at_ms.is_some(),
            pinned_at_ms,
            modified_ms,
            created_ms,
            stats,
            is_daily: is_daily_note_filename(id),
            is_conflict: is_conflict_note_filename(id),
        }))
    }

    pub(super) fn read_document_unlocked(
        &self,
        id: &str,
        meta: &NotesMeta,
    ) -> anyhow::Result<Option<NoteDocument>> {
        let path = self.notes_dir.join(id);
        let Some((content, fs_modified_ms, fs_created_ms)) = read_regular_utf8(&path, id)? else {
            return Ok(None);
        };
        Ok(Some(self.build_document_from_raw(
            id,
            content,
            fs_modified_ms,
            fs_created_ms,
            meta,
        )))
    }

    pub(super) fn build_document_from_raw(
        &self,
        id: &str,
        content: String,
        fs_modified_ms: i64,
        fs_created_ms: i64,
        meta: &NotesMeta,
    ) -> NoteDocument {
        let sha256 = sha256_hex(content.as_bytes());
        let (modified_ms, created_ms) =
            resolve_timestamps(meta, id, &sha256, fs_modified_ms, fs_created_ms);
        let (title, _) = extract_title_and_preview(id, &content);
        let tags = extract_tags(&content);
        let stats = compute_stats(&content);
        let pinned_at_ms = meta.is_pinned(id);
        NoteDocument {
            id: id.to_string(),
            title,
            content,
            sha256,
            tags,
            pinned: pinned_at_ms.is_some(),
            pinned_at_ms,
            modified_ms,
            created_ms,
            stats,
            path: self.notes_dir.join(id),
        }
    }

    pub(super) fn write_note_with_meta_unlocked(
        &self,
        meta: &mut NotesMeta,
        id: &str,
        content: &str,
        now_ms: i64,
        explicit_created_ms: Option<i64>,
    ) -> anyhow::Result<NoteDocument> {
        let path = self.notes_dir.join(id);
        let prior_created = explicit_created_ms.or_else(|| {
            meta.revisions
                .get(id)
                .map(|rev| rev.created_ms)
                .or_else(|| {
                    read_regular_utf8(&path, id)
                        .ok()
                        .flatten()
                        .map(|(_, _, created)| created)
                })
        });
        atomic_write_note_bytes(&path, content.as_bytes())?;
        let post_write_fs_ms = fs::symlink_metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(now_ms);
        let modified_ms = now_ms.max(post_write_fs_ms);
        let sha256 = sha256_hex(content.as_bytes());
        let created_ms = prior_created.unwrap_or(modified_ms);
        meta.revisions.insert(
            id.to_string(),
            NoteRevisionMeta {
                sha256: sha256.clone(),
                modified_ms,
                created_ms,
            },
        );
        meta.tombstones.remove(id);
        meta.prune_expired_tombstones(modified_ms);
        self.save_meta_unlocked(meta)?;

        let (title, _) = extract_title_and_preview(id, content);
        let tags = extract_tags(content);
        let stats = compute_stats(content);
        let pinned_at_ms = meta.is_pinned(id);
        Ok(NoteDocument {
            id: id.to_string(),
            title,
            content: content.to_string(),
            sha256,
            tags,
            pinned: pinned_at_ms.is_some(),
            pinned_at_ms,
            modified_ms,
            created_ms,
            stats,
            path,
        })
    }

    pub(super) fn unique_note_id_unlocked(&self, base_stem: &str) -> anyhow::Result<String> {
        let primary = format!("{base_stem}.md");
        validate_note_filename(&primary)?;
        if fs::symlink_metadata(self.notes_dir.join(&primary)).is_err() {
            return Ok(primary);
        }
        for suffix in 2..10_000 {
            let candidate = format!("{base_stem}-{suffix}.md");
            validate_note_filename(&candidate)?;
            if fs::symlink_metadata(self.notes_dir.join(&candidate)).is_err() {
                return Ok(candidate);
            }
        }
        bail!("could not allocate a unique filename for `{base_stem}`")
    }

    /// Loads `.notes-meta.json`, rejecting symlinks/directories while gracefully recovering
    /// to `NotesMeta::default()` if the metadata file was truncated or corrupted on disk.
    pub(super) fn load_meta_unlocked(&self) -> anyhow::Result<NotesMeta> {
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let path = self.meta_path();
        let fs_meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(NotesMeta::default()),
            Err(err) => return Err(err).context("inspect .notes-meta.json"),
        };
        if fs_meta.file_type().is_symlink() {
            bail!("{NOTES_META_FILE} is a symlink and will not be loaded");
        }
        if !fs_meta.is_file() {
            bail!("{NOTES_META_FILE} is not a regular file");
        }
        if fs_meta.len() > MAX_NOTE_FILE_BYTES {
            return Ok(NotesMeta::default());
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::InvalidData => return Ok(NotesMeta::default()),
            Err(err) => return Err(err).context("read .notes-meta.json"),
        };
        if text.trim().is_empty() {
            return Ok(NotesMeta::default());
        }
        match serde_json::from_str::<NotesMeta>(&text) {
            Ok(mut parsed) => {
                parsed.sanitize();
                Ok(parsed)
            }
            Err(_) => Ok(NotesMeta::default()),
        }
    }

    pub(crate) fn save_meta_unlocked(&self, meta: &NotesMeta) -> anyhow::Result<()> {
        ensure_notes_dir_not_symlink(&self.notes_dir)?;
        let mut text = serde_json::to_string_pretty(meta).context("encode .notes-meta.json")?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        atomic_write_note_bytes(&self.meta_path(), text.as_bytes())
    }
}

fn resolve_timestamps(
    meta: &NotesMeta,
    id: &str,
    sha256: &str,
    fs_modified_ms: i64,
    fs_created_ms: i64,
) -> (i64, i64) {
    match meta.revisions.get(id) {
        Some(rev) if rev.sha256 == sha256 => (rev.modified_ms.max(fs_modified_ms), rev.created_ms),
        Some(rev) => (fs_modified_ms, rev.created_ms.min(fs_created_ms)),
        None => (fs_modified_ms, fs_created_ms),
    }
}
