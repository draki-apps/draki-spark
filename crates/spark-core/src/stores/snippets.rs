//! Saved snippets persisted as `snippets.json` in the Spark config directory.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::io::write_atomic;
use super::vscode_import::import_vscode_into;

const FILE_NAME: &str = "snippets.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SnippetFile {
    snippets: Vec<SnippetEntry>,
}

/// One saved snippet. `id` is a stable slug; `keywords` may be empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub body: String,
}

enum LoadResult {
    Ready(Vec<SnippetEntry>),
    Invalid,
    Empty,
}

/// Atomic reader and writer for `snippets.json`.
pub struct SnippetStore {
    path: PathBuf,
    io: Mutex<()>,
}

impl SnippetStore {
    pub fn new(config_dir: impl AsRef<Path>) -> Self {
        Self {
            path: stored_file_path(config_dir.as_ref()),
            io: Mutex::new(()),
        }
    }

    pub fn file_path(&self) -> PathBuf {
        self.path.clone()
    }

    /// Loads snippets, seeding defaults when the file is missing.
    pub fn list(&self) -> Vec<SnippetEntry> {
        let _guard = lock(&self.io);
        match load_snippets(&self.path) {
            LoadResult::Ready(snippets) => snippets,
            LoadResult::Invalid | LoadResult::Empty => Vec::new(),
        }
    }

    pub fn get(&self, id: &str) -> Option<SnippetEntry> {
        self.list().into_iter().find(|snippet| snippet.id == id)
    }

    pub fn upsert(
        &self,
        id: Option<String>,
        name: String,
        keywords: Vec<String>,
        body: String,
    ) -> anyhow::Result<Vec<SnippetEntry>> {
        let _guard = lock(&self.io);
        upsert_entry(&self.path, id, name, keywords, body)
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
        let _guard = lock(&self.io);
        delete_entry(&self.path, id)
    }

    pub fn import_vscode(&self, source: &Path) -> anyhow::Result<super::SnippetImportReport> {
        let _guard = lock(&self.io);
        import_vscode_into(&self.path, source)
    }
}

pub(super) fn stored_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(FILE_NAME)
}

pub(super) fn load_for_mutation(path: &Path) -> anyhow::Result<Vec<SnippetEntry>> {
    if !path.exists() {
        return Ok(default_snippets());
    }
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    decode_snippets(&bytes).context("snippets.json is invalid")
}

pub(super) fn write_entries(path: &Path, snippets: &[SnippetEntry]) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&SnippetFile {
        snippets: snippets.to_vec(),
    })
    .context("encode snippets")?;
    write_atomic(path, &bytes)
}

pub(super) fn normalize_keywords(keywords: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for keyword in keywords {
        let keyword = keyword.trim().to_owned();
        if keyword.is_empty()
            || normalized
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&keyword))
        {
            continue;
        }
        normalized.push(keyword);
    }
    normalized
}

fn lock(mutex: &Mutex<()>) -> std::sync::MutexGuard<'_, ()> {
    mutex.lock().expect("snippet store mutex poisoned")
}

fn load_snippets(path: &Path) -> LoadResult {
    if !path.exists() {
        let snippets = default_snippets();
        match serde_json::to_vec_pretty(&SnippetFile {
            snippets: snippets.clone(),
        }) {
            Ok(bytes) => match write_atomic(path, &bytes) {
                Ok(()) => LoadResult::Ready(snippets),
                Err(_) => LoadResult::Ready(snippets),
            },
            Err(_) => LoadResult::Ready(snippets),
        }
    } else {
        match std::fs::read(path) {
            Ok(bytes) => match decode_snippets(&bytes) {
                Some(snippets) => LoadResult::Ready(snippets),
                None => LoadResult::Invalid,
            },
            Err(_) => LoadResult::Empty,
        }
    }
}

fn decode_snippets(bytes: &[u8]) -> Option<Vec<SnippetEntry>> {
    if let Ok(file) = serde_json::from_slice::<SnippetFile>(bytes) {
        return Some(file.snippets);
    }
    serde_json::from_slice::<Vec<SnippetEntry>>(bytes).ok()
}

fn default_snippets() -> Vec<SnippetEntry> {
    vec![
        snippet("date", "Date", &["date"], "{date}"),
        snippet("now", "Now", &["now", "datetime"], "{datetime}"),
        snippet("uuid", "UUID", &["uuid", "guid"], "{uuid}"),
        snippet("shrug", "Shrug", &["shrug"], "¯\\_(ツ)_/¯"),
        snippet("lgtm", "LGTM", &["lgtm"], "LGTM! Ship it."),
        snippet(
            "codeblock",
            "Code Block",
            &["code", "codeblock"],
            "```\n\n```",
        ),
    ]
}

fn snippet(id: &str, name: &str, keywords: &[&str], body: &str) -> SnippetEntry {
    SnippetEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        keywords: keywords
            .iter()
            .map(|keyword| (*keyword).to_owned())
            .collect(),
        body: body.to_owned(),
    }
}

fn upsert_entry(
    path: &Path,
    id: Option<String>,
    name: String,
    keywords: Vec<String>,
    body: String,
) -> anyhow::Result<Vec<SnippetEntry>> {
    let name = name.trim().to_owned();
    let body = body.trim().to_owned();
    if name.is_empty() {
        anyhow::bail!("snippet name cannot be empty");
    }
    if body.is_empty() {
        anyhow::bail!("snippet body cannot be empty");
    }
    let keywords = normalize_keywords(keywords);
    let mut snippets = load_for_mutation(path)?;
    match id
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
    {
        Some(id) => {
            if let Some(existing) = snippets.iter_mut().find(|snippet| snippet.id == id) {
                existing.name = name;
                existing.keywords = keywords;
                existing.body = body;
            } else if explicit_id_is_safe(&id) {
                snippets.push(SnippetEntry {
                    id,
                    name,
                    keywords,
                    body,
                });
            } else {
                anyhow::bail!("snippet id `{id}` is invalid");
            }
        }
        None => {
            let id = unique_snippet_id(&snippets, &slugify(&name));
            snippets.push(SnippetEntry {
                id,
                name,
                keywords,
                body,
            });
        }
    }
    write_entries(path, &snippets)?;
    Ok(snippets)
}

fn delete_entry(path: &Path, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
    let mut snippets = load_for_mutation(path)?;
    if !snippets.iter().any(|snippet| snippet.id == id) {
        anyhow::bail!("snippet `{id}` was not found");
    }
    snippets.retain(|snippet| snippet.id != id);
    write_entries(path, &snippets)?;
    Ok(snippets)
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
        "snippet".to_owned()
    } else {
        slug
    }
}

fn unique_snippet_id(snippets: &[SnippetEntry], base: &str) -> String {
    let base = if base.is_empty() { "snippet" } else { base };
    if snippets.iter().all(|snippet| snippet.id != base) {
        return base.to_owned();
    }
    for suffix in 2..10_000 {
        let candidate = format!("{base}-{suffix}");
        if snippets.iter().all(|snippet| snippet.id != candidate) {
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
