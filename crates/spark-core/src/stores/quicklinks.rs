//! Saved quicklinks persisted as `quicklinks.json` in the Spark config directory.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::cache::StoreSnapshotCache;
use super::io::{
    MAX_STORE_FILE_BYTES, StoreFileRead, backup_corrupt_file, lock_poison_tolerant,
    read_store_file, write_atomic,
};

const FILE_NAME: &str = "quicklinks.json";
static QUICKLINK_CACHE: StoreSnapshotCache<QuicklinkEntry> = StoreSnapshotCache::new();

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct QuicklinkFile {
    quicklinks: Vec<QuicklinkEntry>,
}

/// One saved quicklink. `keyword` is stored lowercase and may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuicklinkEntry {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
}

/// Atomic reader and writer for `quicklinks.json`.
pub struct QuicklinkStore {
    path: PathBuf,
    pub(super) io: Mutex<()>,
}

impl QuicklinkStore {
    pub fn new(config_dir: impl AsRef<Path>) -> Self {
        Self {
            path: config_dir.as_ref().join(FILE_NAME),
            io: Mutex::new(()),
        }
    }

    pub fn file_path(&self) -> PathBuf {
        self.path.clone()
    }

    pub fn list(&self) -> Vec<QuicklinkEntry> {
        let _guard = lock_poison_tolerant(&self.io);
        load_or_recover_quicklinks(&self.path, true)
    }

    pub fn upsert(
        &self,
        id: Option<String>,
        name: String,
        keyword: String,
        url_template: String,
    ) -> anyhow::Result<Vec<QuicklinkEntry>> {
        let _guard = lock_poison_tolerant(&self.io);
        upsert_at(&self.path, id, name, keyword, url_template)
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
        let _guard = lock_poison_tolerant(&self.io);
        delete_at(&self.path, id)
    }
}

fn load_or_recover_quicklinks(path: &Path, persist_seed: bool) -> Vec<QuicklinkEntry> {
    if let Some(hit) = QUICKLINK_CACHE.lookup_mature(path) {
        return hit;
    }
    match read_store_file(path, MAX_STORE_FILE_BYTES) {
        StoreFileRead::Missing => {
            QUICKLINK_CACHE.invalidate(path);
            seed_defaults(path, persist_seed)
        }
        StoreFileRead::Bytes(bytes) => {
            if let Some(hit) = QUICKLINK_CACHE.lookup_by_bytes(path, &bytes) {
                return hit;
            }
            if let Some(entries) = decode_entries(&bytes) {
                QUICKLINK_CACHE.put(path, &bytes, &entries);
                entries
            } else {
                QUICKLINK_CACHE.invalidate(path);
                backup_corrupt_file(path, Some(&bytes));
                seed_defaults(path, persist_seed)
            }
        }
        StoreFileRead::CorruptOrOversized => {
            QUICKLINK_CACHE.invalidate(path);
            seed_defaults(path, persist_seed)
        }
        StoreFileRead::Symlink => {
            QUICKLINK_CACHE.invalidate(path);
            default_entries()
        }
        StoreFileRead::IoError => Vec::new(),
    }
}

fn seed_defaults(path: &Path, persist: bool) -> Vec<QuicklinkEntry> {
    let entries = default_entries();
    if persist {
        let _ = write_entries(path, &entries);
    }
    entries
}

fn decode_entries(bytes: &[u8]) -> Option<Vec<QuicklinkEntry>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return None;
    }
    if let Ok(file) = serde_json::from_slice::<QuicklinkFile>(bytes) {
        return Some(file.quicklinks);
    }
    serde_json::from_slice::<Vec<QuicklinkEntry>>(bytes).ok()
}

fn default_entries() -> Vec<QuicklinkEntry> {
    vec![
        entry(
            "crates-io",
            "Crates.io",
            "crate",
            "https://crates.io/search?q={query}",
        ),
        entry(
            "npm",
            "npm",
            "npm",
            "https://www.npmjs.com/search?q={query}",
        ),
        entry(
            "mdn-docs",
            "MDN Docs",
            "mdn",
            "https://developer.mozilla.org/en-US/search?q={query}",
        ),
    ]
}

fn entry(id: &str, name: &str, keyword: &str, url_template: &str) -> QuicklinkEntry {
    QuicklinkEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        keyword: keyword.to_owned(),
        url_template: url_template.to_owned(),
    }
}

fn upsert_at(
    path: &Path,
    id: Option<String>,
    name: String,
    keyword: String,
    url_template: String,
) -> anyhow::Result<Vec<QuicklinkEntry>> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        anyhow::bail!("quicklink name cannot be empty");
    }
    let keyword = normalize_keyword(&keyword)?;
    let url_template = url_template.trim().to_owned();
    validate_template(&url_template)?;
    let mut entries = load_for_mutation(path)?;
    match id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        Some(id) => {
            if let Some(index) = entries.iter().position(|entry| entry.id == id) {
                ensure_unique_keyword(&entries, &id, &keyword)?;
                let entry = &mut entries[index];
                entry.name = name;
                entry.keyword = keyword;
                entry.url_template = url_template;
            } else if explicit_id_is_safe(&id) {
                ensure_unique_keyword(&entries, &id, &keyword)?;
                entries.push(QuicklinkEntry {
                    id,
                    name,
                    keyword,
                    url_template,
                });
            } else {
                anyhow::bail!("quicklink id `{id}` is invalid");
            }
        }
        None => {
            let id = unique_id(&entries, &slugify(&name));
            ensure_unique_keyword(&entries, &id, &keyword)?;
            entries.push(QuicklinkEntry {
                id,
                name,
                keyword,
                url_template,
            });
        }
    }
    write_entries(path, &entries)?;
    Ok(entries)
}

fn delete_at(path: &Path, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
    let mut entries = load_for_mutation(path)?;
    if !entries.iter().any(|entry| entry.id == id) {
        anyhow::bail!("quicklink `{id}` was not found");
    }
    entries.retain(|entry| entry.id != id);
    write_entries(path, &entries)?;
    Ok(entries)
}

fn load_for_mutation(path: &Path) -> anyhow::Result<Vec<QuicklinkEntry>> {
    if let Some(hit) = QUICKLINK_CACHE.lookup_mature(path) {
        return Ok(hit);
    }
    match read_store_file(path, MAX_STORE_FILE_BYTES) {
        StoreFileRead::Missing => Ok(default_entries()),
        StoreFileRead::Bytes(bytes) => {
            if let Some(hit) = QUICKLINK_CACHE.lookup_by_bytes(path, &bytes) {
                return Ok(hit);
            }
            if let Some(entries) = decode_entries(&bytes) {
                QUICKLINK_CACHE.put(path, &bytes, &entries);
                Ok(entries)
            } else {
                QUICKLINK_CACHE.invalidate(path);
                backup_corrupt_file(path, Some(&bytes));
                Ok(default_entries())
            }
        }
        StoreFileRead::CorruptOrOversized => {
            QUICKLINK_CACHE.invalidate(path);
            Ok(default_entries())
        }
        StoreFileRead::Symlink => {
            QUICKLINK_CACHE.invalidate(path);
            anyhow::bail!("refusing to modify symlink `{}`", path.display())
        }
        StoreFileRead::IoError => anyhow::bail!("failed to read `{}`", path.display()),
    }
}

fn write_entries(path: &Path, entries: &[QuicklinkEntry]) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&QuicklinkFile {
        quicklinks: entries.to_vec(),
    })
    .context("encode quicklinks")?;
    write_atomic(path, &bytes)?;
    QUICKLINK_CACHE.put(path, &bytes, entries);
    Ok(())
}

fn normalize_keyword(keyword: &str) -> anyhow::Result<String> {
    let keyword = keyword.trim().to_lowercase();
    if keyword.chars().any(char::is_whitespace) {
        anyhow::bail!("quicklink keyword cannot contain whitespace");
    }
    if keyword.chars().any(char::is_control) {
        anyhow::bail!("quicklink keyword contains invalid characters");
    }
    Ok(keyword)
}

fn ensure_unique_keyword(
    entries: &[QuicklinkEntry],
    except_id: &str,
    keyword: &str,
) -> anyhow::Result<()> {
    if keyword.is_empty() {
        return Ok(());
    }
    if entries
        .iter()
        .any(|entry| entry.id != except_id && entry.keyword == keyword)
    {
        anyhow::bail!("quicklink keyword `{keyword}` is already used");
    }
    Ok(())
}

fn validate_template(template: &str) -> anyhow::Result<()> {
    if template.is_empty() {
        anyhow::bail!("quicklink url cannot be empty");
    }
    if template.chars().any(char::is_control) {
        anyhow::bail!("quicklink url contains invalid characters");
    }
    if is_local_path(template) {
        return Ok(());
    }
    let Some(scheme) = scheme_prefix(template) else {
        anyhow::bail!("quicklink url must be an http(s) URL, an app scheme, or a local path");
    };
    let scheme_lower = scheme.to_ascii_lowercase();
    if is_dangerous_scheme(&scheme_lower) {
        anyhow::bail!("quicklink url scheme `{scheme_lower}` is not allowed");
    }
    let rest = template.get(scheme.len()..).unwrap_or("");
    if !rest.starts_with("://") || rest.len() <= "://".len() {
        anyhow::bail!("quicklink url scheme `{scheme_lower}` must be followed by ://");
    }
    if template.chars().any(char::is_whitespace) {
        anyhow::bail!("quicklink url contains whitespace");
    }
    Ok(())
}

fn is_dangerous_scheme(scheme: &str) -> bool {
    matches!(
        scheme,
        "javascript" | "data" | "file" | "vbscript" | "blob" | "filesystem"
    )
}

fn scheme_prefix(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    let first = *bytes.first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut end = 1;
    while end < bytes.len() {
        let byte = bytes[end];
        if byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.') {
            end += 1;
        } else {
            break;
        }
    }
    (bytes.get(end) == Some(&b':')).then(|| &value[..end])
}

fn is_local_path(value: &str) -> bool {
    value == "~" || value.starts_with("~/") || (value.starts_with('/') && !value.starts_with("//"))
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        "quicklink".to_owned()
    } else {
        slug
    }
}

fn unique_id(entries: &[QuicklinkEntry], base: &str) -> String {
    let base = if base.is_empty() { "quicklink" } else { base };
    if entries.iter().all(|entry| entry.id != base) {
        return base.to_owned();
    }
    for suffix in 2..10_000 {
        let candidate = format!("{base}-{suffix}");
        if entries.iter().all(|entry| entry.id != candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", std::process::id())
}

fn explicit_id_is_safe(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && !id.starts_with('-')
        && !id.ends_with('-')
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}
