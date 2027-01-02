use std::fs;
use std::io::ErrorKind;

use anyhow::{Context, bail};

use super::io::{atomic_write_note_bytes, read_regular_utf8};
use super::markdown::{compute_stats, extract_tags, extract_title_and_preview};
use super::model::{NOTES_META_FILE, NoteDocument, NoteRevisionMeta, NoteSummary, NotesMeta};
use super::sha256::sha256_hex;
use super::store::NotesStore;
use super::validate::{is_conflict_note_filename, is_daily_note_filename, validate_note_filename};

impl NotesStore {
    pub(super) fn collect_all_summaries_unlocked(&self) -> anyhow::Result<Vec<NoteSummary>> {
        let entries = match fs::read_dir(&self.notes_dir) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => {
                return Err(err)
                    .with_context(|| format!("read notes directory {}", self.notes_dir.display()));
            }
        };
        let meta = self.load_meta_unlocked()?;
        let mut summaries = Vec::new();
        for entry in entries {
            let entry = entry.context("read notes directory entry")?;
            let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
                continue;
            };
            if name.starts_with('.') || !name.ends_with(".md") {
                continue;
            }
            if validate_note_filename(&name).is_err() {
                continue;
            }
            let Some(doc) = self.read_document_unlocked(&name, &meta)? else {
                continue;
            };
            let (_, preview) = extract_title_and_preview(&name, &doc.content);
            summaries.push(doc.summary(
                preview,
                is_daily_note_filename(&name),
                is_conflict_note_filename(&name),
            ));
        }
        Ok(summaries)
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
        let sha256 = sha256_hex(content.as_bytes());
        let (modified_ms, created_ms) = match meta.revisions.get(id) {
            Some(rev) if rev.sha256 == sha256 => {
                (rev.modified_ms.max(fs_modified_ms), rev.created_ms)
            }
            Some(rev) => (fs_modified_ms, rev.created_ms.min(fs_created_ms)),
            None => (fs_modified_ms, fs_created_ms),
        };
        let (title, _) = extract_title_and_preview(id, &content);
        let tags = extract_tags(&content);
        let stats = compute_stats(&content);
        let pinned_at_ms = meta.is_pinned(id);
        Ok(Some(NoteDocument {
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
            path,
        }))
    }

    pub(super) fn write_note_with_meta_unlocked(
        &self,
        id: &str,
        content: &str,
        now_ms: i64,
        explicit_created_ms: Option<i64>,
    ) -> anyhow::Result<NoteDocument> {
        let mut meta = self.load_meta_unlocked()?;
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
        let sha256 = sha256_hex(content.as_bytes());
        let created_ms = prior_created.unwrap_or(now_ms);
        meta.revisions.insert(
            id.to_string(),
            NoteRevisionMeta {
                sha256,
                modified_ms: now_ms,
                created_ms,
            },
        );
        meta.tombstones.remove(id);
        meta.prune_expired_tombstones(now_ms);
        self.save_meta_unlocked(&meta)?;
        self.read_document_unlocked(id, &meta)?
            .with_context(|| format!("note `{id}` missing after atomic save"))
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

    pub(super) fn load_meta_unlocked(&self) -> anyhow::Result<NotesMeta> {
        let path = self.meta_path();
        let Some((text, _, _)) = read_regular_utf8(&path, NOTES_META_FILE)? else {
            return Ok(NotesMeta::default());
        };
        serde_json::from_str::<NotesMeta>(&text).context(".notes-meta.json is not valid JSON")
    }

    pub(crate) fn save_meta_unlocked(&self, meta: &NotesMeta) -> anyhow::Result<()> {
        let mut text = serde_json::to_string_pretty(meta).context("encode .notes-meta.json")?;
        if !text.ends_with('\n') {
            text.push('\n');
        }
        atomic_write_note_bytes(&self.meta_path(), text.as_bytes())
    }
}
