use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::config::{SCHEMA_VERSION, SYNCABLE_CONFIG_FILES, validate_syncable_filename};
use super::fsutil::{atomic_write, encode_pretty, reject_if_symlink, unix_now_ms};
use super::notes_io::{
    collect_notes_bundle, inspect_notes_dir, load_notes_meta, read_local_notes,
    validate_remote_bundle,
};
use super::notes_sync::{NotesMergeReport, SyncedNotesBundle, merge_notes_bundle_to_local};
use super::state::SyncedNoteBase;
use crate::notes::NOTES_DIR_NAME;

const MAX_CONFIG_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// One portable config + Quick Notes bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub schema_version: u32,
    pub updated_at_ms: i64,
    pub device_name: String,
    pub files: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<SyncedNotesBundle>,
}

/// Reads allowlisted JSON files and Quick Notes from `config_dir`.
///
/// Missing files are skipped. Symlinks and non-files are rejected. A file that
/// exists but is not valid JSON returns an error so sync cannot upload a
/// partial bundle over a good remote copy. Files outside
/// [`SYNCABLE_CONFIG_FILES`], including `webdav.json` and `webdav_state.json`,
/// are ignored.
pub fn collect_local_snapshot(config_dir: &Path) -> anyhow::Result<ConfigSnapshot> {
    collect_local_snapshot_for(config_dir, true)
}

pub(super) fn collect_local_snapshot_for(
    config_dir: &Path,
    sync_notes: bool,
) -> anyhow::Result<ConfigSnapshot> {
    reject_if_symlink(config_dir, "config directory")?;
    if !config_dir.is_dir() {
        bail!("config directory {} does not exist", config_dir.display());
    }
    let updated_at_ms = unix_now_ms()?;
    let mut files = BTreeMap::new();
    for name in SYNCABLE_CONFIG_FILES {
        let path = config_dir.join(name);
        if matches!(inspect_local_file(&path, name)?, LocalFile::Missing) {
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::InvalidData => {
                bail!("{name} is not valid UTF-8 JSON");
            }
            Err(err) => return Err(err).context(format!("read {name}")),
        };
        let value = serde_json::from_str::<Value>(&text).with_context(|| {
            format!(
                "{name} is not valid JSON; fix or remove it before syncing so a partial snapshot is not uploaded"
            )
        })?;
        files.insert((*name).to_string(), value);
    }
    let notes = if sync_notes {
        collect_notes_bundle(config_dir, updated_at_ms)?
    } else {
        None
    };
    Ok(ConfigSnapshot {
        schema_version: SCHEMA_VERSION,
        updated_at_ms,
        device_name: device_name(),
        files,
        notes,
    })
}

/// Restores a snapshot into `config_dir`.
///
/// Pre-validates `schema_version`, remote filenames, local symlink invariants,
/// and note metadata before writing any backups, notes, or config files so
/// failed validation never leaves partial writes on disk.
pub fn apply_snapshot_to_local(
    config_dir: &Path,
    snapshot: &ConfigSnapshot,
) -> anyhow::Result<Vec<String>> {
    let (names, _, _) = apply_snapshot_for(config_dir, snapshot, true, &BTreeMap::new())?;
    Ok(names)
}

pub(super) fn apply_snapshot_for(
    config_dir: &Path,
    snapshot: &ConfigSnapshot,
    sync_notes: bool,
    base_notes: &BTreeMap<String, SyncedNoteBase>,
) -> anyhow::Result<(
    Vec<String>,
    NotesMergeReport,
    BTreeMap<String, SyncedNoteBase>,
)> {
    if snapshot.schema_version != SCHEMA_VERSION {
        bail!(
            "unsupported config snapshot schema_version {}; expected {SCHEMA_VERSION}",
            snapshot.schema_version
        );
    }
    reject_if_symlink(config_dir, "config directory")?;
    let mut names = Vec::with_capacity(snapshot.files.len());
    for name in snapshot.files.keys() {
        validate_syncable_filename(name)?;
        names.push(name.clone());
    }
    names.sort();

    // Pre-encode all incoming config payloads and pre-check local symlink/file invariants
    // BEFORE mutating `notes/` or `.webdav-backup/` so no partial writes occur on error.
    let mut encoded_configs = Vec::with_capacity(names.len());
    for name in &names {
        let value = snapshot
            .files
            .get(name)
            .context("validated snapshot file disappeared")?;
        let bytes = encode_pretty(value).with_context(|| format!("encode {name}"))?;
        encoded_configs.push((name.as_str(), bytes, name.ends_with(".enc.json")));
    }
    let existing_local_configs = preflight_local_config_files(config_dir)?;
    if sync_notes && let Some(remote_notes) = &snapshot.notes {
        validate_remote_bundle(remote_notes)?;
        if inspect_notes_dir(config_dir)? {
            let notes_dir = config_dir.join(NOTES_DIR_NAME);
            let meta = load_notes_meta(&notes_dir)?;
            let _ = read_local_notes(&notes_dir, &meta)?;
        }
        reject_if_symlink(
            &config_dir.join(".webdav-backup").join(NOTES_DIR_NAME),
            ".webdav-backup/notes",
        )?;
    }

    let now_ms = unix_now_ms()?;
    let (notes_report, next_base) = match (&snapshot.notes, sync_notes) {
        (Some(remote_notes), true) => {
            merge_notes_bundle_to_local(config_dir, remote_notes, base_notes, now_ms)?
        }
        _ => (NotesMergeReport::default(), base_notes.clone()),
    };

    backup_allowlisted_files(config_dir, &existing_local_configs)?;
    for (name, bytes, private) in &encoded_configs {
        atomic_write(&config_dir.join(name), bytes, *private)
            .with_context(|| format!("write {name}"))?;
    }
    Ok((names, notes_report, next_base))
}

enum LocalFile {
    Missing,
    File,
}

fn inspect_local_file(path: &Path, name: &str) -> anyhow::Result<LocalFile> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            bail!("{name} is a symlink and will not be synced");
        }
        Ok(meta) if meta.is_file() => {
            if meta.len() > MAX_CONFIG_FILE_BYTES {
                bail!("{name} is larger than {MAX_CONFIG_FILE_BYTES} bytes");
            }
            Ok(LocalFile::File)
        }
        Ok(_) => bail!("{name} is not a regular file"),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(LocalFile::Missing),
        Err(err) => Err(err).context(format!("inspect {name}")),
    }
}

fn preflight_local_config_files(config_dir: &Path) -> anyhow::Result<Vec<&'static str>> {
    reject_if_symlink(&config_dir.join(".webdav-backup"), ".webdav-backup")?;
    let mut existing = Vec::new();
    for name in SYNCABLE_CONFIG_FILES {
        let source = config_dir.join(name);
        if matches!(inspect_local_file(&source, name)?, LocalFile::File) {
            reject_if_symlink(
                &config_dir.join(".webdav-backup").join(name),
                &format!(".webdav-backup/{name}"),
            )?;
            existing.push(*name);
        }
    }
    Ok(existing)
}

fn backup_allowlisted_files(config_dir: &Path, existing: &[&str]) -> anyhow::Result<()> {
    let backup_dir = config_dir.join(".webdav-backup");
    reject_if_symlink(&backup_dir, ".webdav-backup")?;
    fs::create_dir_all(&backup_dir)
        .with_context(|| format!("create backup directory {}", backup_dir.display()))?;
    for name in existing {
        let bytes = fs::read(config_dir.join(name)).with_context(|| format!("read {name}"))?;
        let private = name.ends_with(".enc.json");
        atomic_write(&backup_dir.join(name), &bytes, private)
            .with_context(|| format!("back up {name}"))?;
    }
    Ok(())
}

fn device_name() -> String {
    env_device_name("SPARK_DEVICE_NAME")
        .or_else(|| env_device_name("HOSTNAME"))
        .or_else(command_device_name)
        .unwrap_or_else(|| "spark".to_string())
}

fn env_device_name(key: &str) -> Option<String> {
    sanitize_device_name(&std::env::var(key).ok()?)
}

fn command_device_name() -> Option<String> {
    let output = std::process::Command::new("hostname").output().ok()?;
    if !output.status.success() {
        return None;
    }
    sanitize_device_name(&String::from_utf8_lossy(&output.stdout))
}

fn sanitize_device_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut name = String::new();
    for ch in trimmed.chars().take(128) {
        if ch.is_control() {
            name.push('_');
        } else {
            name.push(ch);
        }
    }
    Some(name)
}
