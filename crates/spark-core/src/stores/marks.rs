//! Global single-letter marks persisted as `marks.json` in the Spark config directory.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::io::{
    MAX_STORE_FILE_BYTES, StoreFileRead, backup_corrupt_file, read_store_file, write_atomic,
};

const FILE_NAME: &str = "marks.json";
const SCHEMA_VERSION: u32 = 1;

/// Target category for a global single-letter mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    Dir,
    File,
    App,
    Url,
}

/// One pinned single-letter mark (`'a'..='z'`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkEntry {
    pub slot: char,
    pub label: String,
    pub kind: MarkKind,
    pub target: String,
    #[serde(default)]
    pub icon_key: String,
    #[serde(default)]
    pub pinned_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct MarkFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    marks: Vec<MarkEntry>,
}

fn default_version() -> u32 {
    SCHEMA_VERSION
}

/// In-memory map of single-letter marks backed by `<config_dir>/marks.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarkStore {
    marks: BTreeMap<char, MarkEntry>,
}

impl MarkStore {
    /// Creates an empty mark store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Canonical path to `marks.json` inside `config_dir`.
    pub fn file_path(config_dir: &Path) -> PathBuf {
        config_dir.join(FILE_NAME)
    }

    /// Returns true when `ch` is an ASCII letter (`a-z` or `A-Z`).
    pub fn is_valid_slot(ch: char) -> bool {
        ch.is_ascii_alphabetic()
    }

    /// Loads `<config_dir>/marks.json` with bounded file size and symlink rejection.
    ///
    /// Missing files yield an empty store (or normalized BDD `marks_seed` when
    /// active). Corrupt or oversized JSON files are backed up to
    /// `marks.json.corrupt` and yield a clean empty fallback store. Symlinks are
    /// never followed or modified.
    pub fn load(config_dir: &Path) -> Self {
        let path = Self::file_path(config_dir);
        match read_store_file(&path, MAX_STORE_FILE_BYTES) {
            StoreFileRead::Missing => {
                if let Some(fixture) = crate::bdd_fixture::active() {
                    let seed = fixture.marks_seed();
                    if !seed.is_empty() {
                        return Self::from_raw_entries(seed.iter().cloned());
                    }
                }
                Self::default()
            }
            StoreFileRead::Bytes(bytes) => {
                if let Some(entries) = decode_entries(&bytes) {
                    Self::from_raw_entries(entries)
                } else {
                    backup_corrupt_file(&path, Some(&bytes));
                    Self::default()
                }
            }
            StoreFileRead::CorruptOrOversized | StoreFileRead::Symlink | StoreFileRead::IoError => {
                Self::default()
            }
        }
    }

    /// Atomically writes `<config_dir>/marks.json` in deterministic slot order.
    pub fn save(&self, config_dir: &Path) -> anyhow::Result<()> {
        let path = Self::file_path(config_dir);
        let payload = MarkFile {
            version: SCHEMA_VERSION,
            marks: self.list(),
        };
        let bytes = serde_json::to_vec_pretty(&payload).context("encode marks.json")?;
        write_atomic(&path, &bytes)
    }

    /// Returns all marks sorted deterministically by slot ascending (`'a'..'z'`).
    pub fn list(&self) -> Vec<MarkEntry> {
        self.marks.values().cloned().collect()
    }

    /// Looks up a mark by ASCII letter slot (case-insensitive).
    pub fn get(&self, slot: char) -> Option<&MarkEntry> {
        normalize_slot(slot).and_then(|key| self.marks.get(&key))
    }

    /// Inserts or replaces a mark after validating and normalizing its fields.
    pub fn set(&mut self, entry: MarkEntry) -> anyhow::Result<MarkEntry> {
        let normalized = normalize_entry(entry)?;
        self.marks.insert(normalized.slot, normalized.clone());
        Ok(normalized)
    }

    /// Removes and returns the mark assigned to `slot` (case-insensitive).
    pub fn remove(&mut self, slot: char) -> Option<MarkEntry> {
        normalize_slot(slot).and_then(|key| self.marks.remove(&key))
    }

    /// Removes every mark from the store.
    pub fn clear(&mut self) {
        self.marks.clear();
    }

    /// Finds the lowest-slot mark whose target matches `target` after trimming.
    pub fn find_slot(&self, target: &str) -> Option<char> {
        let needle = target.trim();
        if needle.is_empty() {
            return None;
        }
        self.marks
            .iter()
            .find(|(_, entry)| entry.target == needle)
            .map(|(slot, _)| *slot)
    }

    /// Returns up to `max` marks in deterministic ascending slot order for query-bar chips.
    pub fn stacked_chips(&self, max: usize) -> Vec<MarkEntry> {
        self.marks.values().take(max).cloned().collect()
    }

    /// Number of stored marks.
    pub fn len(&self) -> usize {
        self.marks.len()
    }

    /// Returns true when no marks are stored.
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    fn from_raw_entries(entries: impl IntoIterator<Item = MarkEntry>) -> Self {
        let mut store = Self::default();
        for entry in entries {
            if let Ok(normalized) = normalize_entry(entry) {
                store.marks.insert(normalized.slot, normalized);
            }
        }
        store
    }
}

fn normalize_slot(slot: char) -> Option<char> {
    MarkStore::is_valid_slot(slot).then(|| slot.to_ascii_lowercase())
}

fn normalize_entry(entry: MarkEntry) -> anyhow::Result<MarkEntry> {
    let Some(slot) = normalize_slot(entry.slot) else {
        anyhow::bail!("mark slot `{}` must be an ASCII letter a-z", entry.slot);
    };
    let target = entry.target.trim().to_owned();
    if target.is_empty() || target.chars().any(char::is_control) {
        anyhow::bail!("mark target cannot be empty or contain control characters");
    }
    Ok(MarkEntry {
        slot,
        label: entry.label.trim().to_owned(),
        kind: entry.kind,
        target,
        icon_key: entry.icon_key.trim().to_owned(),
        pinned_at_ms: entry.pinned_at_ms,
    })
}

fn decode_entries(bytes: &[u8]) -> Option<Vec<MarkEntry>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    if let Ok(file) = serde_json::from_slice::<MarkFile>(bytes) {
        return Some(file.marks);
    }
    serde_json::from_slice::<Vec<MarkEntry>>(bytes).ok()
}
