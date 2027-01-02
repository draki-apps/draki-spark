use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, bail};

use super::fsutil::{atomic_write, reject_if_symlink};
use super::notes_sync::{SyncedNoteEntry, SyncedNotesBundle};
use crate::notes::{
    NOTES_DIR_NAME, NOTES_META_FILE, NotesMeta, read_regular_utf8, sha256_hex,
    validate_note_filename,
};

/// Inspects `<config_dir>/notes` and rejects symlinks or non-directory paths.
pub(super) fn inspect_notes_dir(config_dir: &Path) -> anyhow::Result<bool> {
    let notes_dir = config_dir.join(NOTES_DIR_NAME);
    match fs::symlink_metadata(&notes_dir) {
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("notes directory is a symlink and will not be synced");
        }
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => bail!("notes path {} is not a directory", notes_dir.display()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).context("inspect notes directory"),
    }
}

/// Collects `<config_dir>/notes/*.md` and `.notes-meta.json` (pruning tombstones older than 30d).
pub(super) fn collect_notes_bundle(
    config_dir: &Path,
    now_ms: i64,
) -> anyhow::Result<Option<SyncedNotesBundle>> {
    if !inspect_notes_dir(config_dir)? {
        return Ok(None);
    }
    let notes_dir = config_dir.join(NOTES_DIR_NAME);
    let mut meta = load_notes_meta(&notes_dir)?;
    meta.prune_expired_tombstones(now_ms);
    let files = read_local_notes(&notes_dir, &meta)?;
    for live_id in files.keys() {
        meta.tombstones.remove(live_id);
    }

    if files.is_empty() && meta.pins.is_empty() && meta.tombstones.is_empty() {
        return Ok(None);
    }
    Ok(Some(SyncedNotesBundle { files, meta }))
}

pub(super) fn validate_remote_bundle(bundle: &SyncedNotesBundle) -> anyhow::Result<()> {
    for id in bundle.files.keys() {
        validate_note_filename(id)?;
    }
    for id in bundle.meta.pins.keys() {
        validate_note_filename(id)?;
    }
    for id in bundle.meta.tombstones.keys() {
        validate_note_filename(id)?;
    }
    Ok(())
}

pub(super) fn load_notes_meta(notes_dir: &Path) -> anyhow::Result<NotesMeta> {
    let meta_path = notes_dir.join(NOTES_META_FILE);
    let Some((text, _, _)) = read_regular_utf8(&meta_path, NOTES_META_FILE)? else {
        return Ok(NotesMeta::default());
    };
    serde_json::from_str::<NotesMeta>(&text).context(".notes-meta.json is not valid JSON")
}

pub(super) fn read_local_notes(
    notes_dir: &Path,
    meta: &NotesMeta,
) -> anyhow::Result<BTreeMap<String, SyncedNoteEntry>> {
    let mut out = BTreeMap::new();
    for entry in fs::read_dir(notes_dir)
        .with_context(|| format!("read notes directory {}", notes_dir.display()))?
    {
        let entry = entry.context("read notes directory entry")?;
        let Some(name) = entry.file_name().to_str().map(ToOwned::to_owned) else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(".md") {
            continue;
        }
        validate_note_filename(&name)?;
        let path = notes_dir.join(&name);
        let Some((content, fs_mod, fs_created)) = read_regular_utf8(&path, &name)? else {
            continue;
        };
        let sha256 = sha256_hex(content.as_bytes());
        let (modified_ms, created_ms) = match meta.revisions.get(&name) {
            Some(rev) if rev.sha256 == sha256 => (rev.modified_ms.max(fs_mod), rev.created_ms),
            Some(rev) => (fs_mod, rev.created_ms.min(fs_created)),
            None => (fs_mod, fs_created),
        };
        out.insert(
            name,
            SyncedNoteEntry {
                content,
                sha256,
                modified_ms,
                created_ms,
            },
        );
    }
    Ok(out)
}

pub(super) fn backup_existing_notes(
    config_dir: &Path,
    notes_dir: &Path,
    local_files: &BTreeMap<String, SyncedNoteEntry>,
) -> anyhow::Result<()> {
    let meta_src = notes_dir.join(NOTES_META_FILE);
    let meta_bytes =
        read_regular_utf8(&meta_src, NOTES_META_FILE)?.map(|(text, _, _)| text.into_bytes());
    if local_files.is_empty() && meta_bytes.is_none() {
        return Ok(());
    }
    let backup_root = config_dir.join(".webdav-backup");
    reject_if_symlink(&backup_root, ".webdav-backup")?;
    let backup_notes = backup_root.join(NOTES_DIR_NAME);
    reject_if_symlink(&backup_notes, ".webdav-backup/notes")?;
    fs::create_dir_all(&backup_notes)
        .with_context(|| format!("create notes backup directory {}", backup_notes.display()))?;
    for (id, entry) in local_files {
        atomic_write(&backup_notes.join(id), entry.content.as_bytes(), true)
            .with_context(|| format!("back up note {id}"))?;
    }
    if let Some(bytes) = meta_bytes {
        atomic_write(&backup_notes.join(NOTES_META_FILE), &bytes, true)
            .context("back up .notes-meta.json")?;
    }
    Ok(())
}
