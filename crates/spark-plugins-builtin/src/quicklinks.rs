//! Saved quicklinks with `{query}` / `{raw_query}` templates, app schemes, and local paths.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "quicklinks",
    name: "Quicklinks",
    description: "Open saved links, search templates, and local paths",
    trigger: "ql",
    icon_key: "globe",
    accent_hex: "#006CEC",
    category: "Web",
    placeholder: "Search quicklinks or type <keyword> <query>",
    debounce_ms: 0,
};

const FILE_NAME: &str = "quicklinks.json";
const QUERY_TOKEN: &str = "{query}";
const RAW_TOKEN: &str = "{raw_query}";
const DIRECT_SCORE: i64 = 9_200;
const EXACT_SCORE: i64 = 9_000;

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

#[derive(Clone)]
pub(crate) struct QuicklinksPlugin {
    config_dir: PathBuf,
    io: Arc<Mutex<()>>,
}

impl QuicklinksPlugin {
    pub(crate) fn new(config_dir: PathBuf) -> Self {
        Self {
            config_dir,
            io: Arc::new(Mutex::new(())),
        }
    }

    pub(crate) fn file_path(&self) -> PathBuf {
        self.config_dir.join(FILE_NAME)
    }

    pub(crate) fn list_entries(&self) -> Vec<QuicklinkEntry> {
        let _guard = util::lock(&self.io);
        match load_quicklinks(&self.file_path()) {
            LoadResult::Ready(entries) => entries,
            LoadResult::Invalid | LoadResult::Empty => Vec::new(),
        }
    }

    pub(crate) fn upsert_entry(
        &self,
        id: Option<String>,
        name: String,
        keyword: String,
        url_template: String,
    ) -> anyhow::Result<Vec<QuicklinkEntry>> {
        let _guard = util::lock(&self.io);
        upsert_at(&self.file_path(), id, name, keyword, url_template)
    }

    pub(crate) fn delete_entry(&self, id: &str) -> anyhow::Result<Vec<QuicklinkEntry>> {
        let _guard = util::lock(&self.io);
        delete_at(&self.file_path(), id)
    }

    /// True when a global (non-`ql`) query should route to this plugin.
    ///
    /// Does not create or rewrite `quicklinks.json`.
    pub(crate) fn matches_global(&self, query: &str) -> bool {
        let _guard = util::lock(&self.io);
        let entries = entries_for_match(&self.file_path());
        matches_global_query(&entries, query)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let path = self.file_path();
        let io = Arc::clone(&self.io);
        let loaded = util::blocking(cancel, move || {
            let _guard = util::lock(&io);
            load_quicklinks(&path)
        })
        .await
        .unwrap_or(LoadResult::Empty);
        if cancel.is_cancelled() {
            return Vec::new();
        }
        match loaded {
            LoadResult::Ready(entries) => items_for(&entries, ctx),
            LoadResult::Invalid => vec![guide_item()],
            LoadResult::Empty => Vec::new(),
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        _payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        anyhow::bail!("unsupported quicklinks action `{action_id}`")
    }
}

impl BuiltinPlugin for QuicklinksPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

enum LoadResult {
    Ready(Vec<QuicklinkEntry>),
    Invalid,
    Empty,
}

enum Hit<'a> {
    Bare(&'a QuicklinkEntry),
    Search(&'a QuicklinkEntry, String),
}

struct Resolved {
    value: String,
    is_path: bool,
}

fn load_quicklinks(path: &Path) -> LoadResult {
    if !path.exists() {
        let entries = default_entries();
        match serde_json::to_vec_pretty(&QuicklinkFile {
            quicklinks: entries.clone(),
        }) {
            Ok(bytes) => match util::write_atomic(path, &bytes) {
                Ok(()) => LoadResult::Ready(entries),
                Err(_) => LoadResult::Ready(entries),
            },
            Err(_) => LoadResult::Ready(entries),
        }
    } else {
        match std::fs::read(path) {
            Ok(bytes) => match decode_entries(&bytes) {
                Some(entries) => LoadResult::Ready(entries),
                None => LoadResult::Invalid,
            },
            Err(_) => LoadResult::Empty,
        }
    }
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

fn entries_for_match(path: &Path) -> Vec<QuicklinkEntry> {
    if !path.exists() {
        return default_entries();
    }
    match std::fs::read(path) {
        Ok(bytes) => decode_entries(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn matches_global_query(entries: &[QuicklinkEntry], query: &str) -> bool {
    classify(entries, query).is_some()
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
    if !path.exists() {
        return Ok(default_entries());
    }
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    decode_entries(&bytes).context("quicklinks.json is invalid")
}

fn write_entries(path: &Path, entries: &[QuicklinkEntry]) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&QuicklinkFile {
        quicklinks: entries.to_vec(),
    })
    .context("encode quicklinks")?;
    util::write_atomic(path, &bytes)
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
    if bytes.get(end) == Some(&b':') {
        Some(&value[..end])
    } else {
        None
    }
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

fn items_for(entries: &[QuicklinkEntry], ctx: &QueryContext) -> Vec<SearchItem> {
    let text = util::search_text(ctx);
    if is_ql(ctx) {
        list_items(entries, text)
    } else {
        global_items(entries, text)
    }
}

fn is_ql(ctx: &QueryContext) -> bool {
    util::normalized_trigger(ctx).is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger))
}

fn list_items(entries: &[QuicklinkEntry], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for entry in entries {
        let Some(score) = scorer.score(&[
            entry.name.as_str(),
            entry.keyword.as_str(),
            entry.url_template.as_str(),
        ]) else {
            continue;
        };
        items.push(entry_item(
            entry,
            &resolve_bare(&entry.url_template),
            score,
            false,
        ));
    }
    util::sort_items(&mut items);
    items
}

fn global_items(entries: &[QuicklinkEntry], query: &str) -> Vec<SearchItem> {
    let Some(hit) = classify(entries, query) else {
        return Vec::new();
    };
    let item = match hit {
        Hit::Bare(entry) => entry_item(
            entry,
            &resolve_bare(&entry.url_template),
            EXACT_SCORE,
            false,
        ),
        Hit::Search(entry, arg) => entry_item(
            entry,
            &resolve_arg(&entry.url_template, &arg),
            DIRECT_SCORE,
            true,
        ),
    };
    vec![item]
}

fn classify<'a>(entries: &'a [QuicklinkEntry], query: &str) -> Option<Hit<'a>> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    if let Some((keyword, arg)) = split_keyword(query) {
        let folded = keyword.to_lowercase();
        if let Some(entry) = entries.iter().find(|entry| entry.keyword == folded) {
            return Some(Hit::Search(entry, arg.to_owned()));
        }
    }
    if let Some(entry) = entries
        .iter()
        .find(|entry| entry.name.to_lowercase() == query.to_lowercase())
    {
        return Some(Hit::Bare(entry));
    }
    if let Some(entry) = entries
        .iter()
        .find(|entry| !entry.keyword.is_empty() && entry.keyword == query.to_lowercase())
    {
        return Some(Hit::Bare(entry));
    }
    None
}

fn split_keyword(input: &str) -> Option<(&str, &str)> {
    let (keyword, rest) = input.split_once(char::is_whitespace)?;
    let arg = rest.trim();
    if keyword.is_empty() || arg.is_empty() {
        None
    } else {
        Some((keyword, arg))
    }
}

fn entry_item(entry: &QuicklinkEntry, target: &Resolved, score: i64, direct: bool) -> SearchItem {
    let subtitle = if direct {
        target.value.clone()
    } else if entry.keyword.is_empty() {
        entry.url_template.clone()
    } else {
        format!("{} · {}", entry.keyword, entry.url_template)
    };
    let (primary, secondary) = target_actions(target);
    util::draft_item(ItemDraft {
        id: if direct {
            format!("quicklinks:{}:open", entry.id)
        } else {
            format!("quicklinks:{}", entry.id)
        },
        title: entry.name.clone(),
        subtitle,
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: target.is_path.then(|| target.value.clone()),
        preview_text: Some(if direct {
            target.value.clone()
        } else {
            entry.url_template.clone()
        }),
        badge: Some("Quicklink".to_owned()),
        score,
        primary,
        secondary,
    })
}

fn target_actions(target: &Resolved) -> (ItemAction, Vec<spark_core::NamedAction>) {
    if target.is_path {
        (
            ItemAction::OpenPath {
                path: target.value.clone(),
            },
            vec![util::named(
                "copy-path",
                "Copy Path",
                "⇧⌘C",
                ItemAction::CopyPath {
                    path: target.value.clone(),
                },
            )],
        )
    } else {
        (
            ItemAction::OpenUrl {
                url: target.value.clone(),
            },
            vec![util::named(
                "copy-url",
                "Copy URL",
                "⌘C",
                ItemAction::CopyText {
                    text: target.value.clone(),
                },
            )],
        )
    }
}

fn resolve_arg(template: &str, arg: &str) -> Resolved {
    let expanded = expand_placeholders(template, arg, &encode_query_component(arg));
    if is_local_path(template) || is_local_path(&expanded) {
        Resolved {
            value: expand_home(&expanded),
            is_path: true,
        }
    } else {
        Resolved {
            value: expanded,
            is_path: false,
        }
    }
}

fn resolve_bare(template: &str) -> Resolved {
    if is_local_path(template) {
        Resolved {
            value: expand_home(&local_base(template)),
            is_path: true,
        }
    } else {
        Resolved {
            value: url_base(template),
            is_path: false,
        }
    }
}

fn expand_placeholders(template: &str, raw: &str, encoded: &str) -> String {
    let mut out = String::with_capacity(template.len() + raw.len());
    let mut rest = template;
    while let Some((index, token)) = earliest_placeholder(rest) {
        out.push_str(&rest[..index]);
        if token == RAW_TOKEN {
            out.push_str(raw);
        } else {
            out.push_str(encoded);
        }
        rest = &rest[index + token.len()..];
    }
    out.push_str(rest);
    out
}

fn earliest_placeholder(text: &str) -> Option<(usize, &'static str)> {
    let query_at = text.find(QUERY_TOKEN);
    let raw_at = text.find(RAW_TOKEN);
    match (query_at, raw_at) {
        (Some(query_at), Some(raw_at)) if raw_at < query_at => Some((raw_at, RAW_TOKEN)),
        (Some(query_at), Some(_)) => Some((query_at, QUERY_TOKEN)),
        (Some(query_at), None) => Some((query_at, QUERY_TOKEN)),
        (None, Some(raw_at)) => Some((raw_at, RAW_TOKEN)),
        (None, None) => None,
    }
}

fn encode_query_component(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(*byte));
            }
            _ => {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(byte >> 4)]));
                encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    encoded
}

fn url_base(template: &str) -> String {
    let Some((index, _)) = earliest_placeholder(template) else {
        return template.to_owned();
    };
    let head = &template[..index];
    if let Some(cut) = head.find(['?', '#']) {
        return head[..cut].to_owned();
    }
    if let Some(slash) = head.rfind('/') {
        return head[..=slash].to_owned();
    }
    head.to_owned()
}

fn local_base(template: &str) -> String {
    let Some((index, _)) = earliest_placeholder(template) else {
        return template.to_owned();
    };
    let head = &template[..index];
    if let Some(slash) = head.rfind('/') {
        return head[..=slash].to_owned();
    }
    if head.is_empty() {
        template.to_owned()
    } else {
        head.to_owned()
    }
}

fn expand_home(path: &str) -> String {
    let Some(rest) = home_relative(path) else {
        return path.to_owned();
    };
    let Some(home) = dirs::home_dir() else {
        return path.to_owned();
    };
    let home = home.display().to_string();
    if rest.is_empty() {
        return home;
    }
    if home.ends_with(['/', '\\']) {
        format!("{home}{rest}")
    } else {
        format!("{home}/{rest}")
    }
}

fn home_relative(path: &str) -> Option<&str> {
    if path == "~" {
        Some("")
    } else {
        path.strip_prefix("~/")
    }
}

fn guide_item() -> SearchItem {
    util::draft_item(ItemDraft {
        id: "quicklinks:invalid".to_owned(),
        title: "quicklinks.json is invalid".to_owned(),
        subtitle: "Fix the file in the Spark config directory. It was left unchanged.".to_owned(),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Quicklink".to_owned()),
        score: 1,
        primary: ItemAction::CopyText {
            text: "quicklinks.json is invalid".to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(trigger: Option<&str>, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: match trigger {
                Some(trigger) if terms.is_empty() => trigger.to_owned(),
                Some(trigger) => format!("{trigger} {terms}"),
                None => terms.to_owned(),
            },
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn open_url(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::OpenUrl { url } => url,
            other => panic!("expected OpenUrl, got {other:?}"),
        }
    }

    fn open_path(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::OpenPath { path } => path,
            other => panic!("expected OpenPath, got {other:?}"),
        }
    }

    fn joined_home(rest: &str) -> String {
        let home = dirs::home_dir().expect("home").display().to_string();
        if rest.is_empty() {
            home
        } else if home.ends_with(['/', '\\']) {
            format!("{home}{rest}")
        } else {
            format!("{home}/{rest}")
        }
    }

    #[test]
    fn metadata_matches_the_quicklinks_contract() {
        let plugin = QuicklinksPlugin::new(PathBuf::from("/tmp/spark-quicklinks-meta"));
        let meta = plugin.meta();
        assert_eq!(meta.id, "quicklinks");
        assert_eq!(meta.name, "Quicklinks");
        assert_eq!(meta.trigger, "ql");
        assert_eq!(meta.icon_key, "globe");
        assert_eq!(meta.accent_hex, "#006CEC");
        assert_eq!(meta.category, "Web");
        assert_eq!(
            meta.placeholder,
            "Search quicklinks or type <keyword> <query>"
        );
        assert_eq!(meta.debounce_ms, 0);
        assert!(plugin.file_path().ends_with(FILE_NAME));
    }

    #[test]
    fn seeds_three_defaults_and_does_not_overwrite_invalid_or_custom_json() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("config");
        let plugin = QuicklinksPlugin::new(nested);
        assert!(!plugin.file_path().exists());
        assert!(plugin.matches_global("crate tokio"));
        assert!(!plugin.file_path().exists());

        let entries = plugin.list_entries();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.id.as_str())
                .collect::<Vec<_>>(),
            ["crates-io", "npm", "mdn-docs"]
        );
        assert_eq!(entries[0].keyword, "crate");
        assert_eq!(
            entries[0].url_template,
            "https://crates.io/search?q={query}"
        );
        assert_eq!(entries[1].name, "npm");
        assert_eq!(
            entries[1].url_template,
            "https://www.npmjs.com/search?q={query}"
        );
        assert_eq!(entries[2].keyword, "mdn");
        assert_eq!(
            entries[2].url_template,
            "https://developer.mozilla.org/en-US/search?q={query}"
        );
        let seeded = std::fs::read(plugin.file_path()).unwrap();
        assert!(seeded.windows(12).any(|window| window == b"\"quicklinks\""));
        assert_eq!(plugin.list_entries(), entries);
        assert_eq!(std::fs::read(plugin.file_path()).unwrap(), seeded);

        let custom = vec![entry("hi", "Hello", "hi", "https://example.com/{query}")];
        let custom_bytes = serde_json::to_vec_pretty(&custom).unwrap();
        std::fs::write(plugin.file_path(), &custom_bytes).unwrap();
        assert_eq!(plugin.list_entries(), custom);
        assert_eq!(std::fs::read(plugin.file_path()).unwrap(), custom_bytes);

        std::fs::write(plugin.file_path(), b"{").unwrap();
        assert!(plugin.list_entries().is_empty());
        assert_eq!(std::fs::read(plugin.file_path()).unwrap(), b"{");
        assert!(!plugin.matches_global("crate tokio"));
        assert_eq!(std::fs::read(plugin.file_path()).unwrap(), b"{");
    }

    #[test]
    fn crud_rejects_dangerous_schemes_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = QuicklinksPlugin::new(dir.path().to_path_buf());
        let path = plugin.file_path();

        let err = plugin
            .upsert_entry(None, "  ".into(), "x".into(), "https://example.com".into())
            .unwrap_err();
        assert!(err.to_string().contains("name"));
        let err = plugin
            .upsert_entry(None, "Hello".into(), "x".into(), " \n ".into())
            .unwrap_err();
        assert!(err.to_string().contains("url"));
        let err = plugin
            .upsert_entry(
                None,
                "Hello".into(),
                "my link".into(),
                "https://example.com".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("whitespace"));
        for scheme in [
            "javascript:alert(1)",
            "  JaVaScRiPt:alert(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
            "vbscript:msgbox(1)",
        ] {
            let err = plugin
                .upsert_entry(None, "Bad".into(), "bad".into(), scheme.into())
                .unwrap_err();
            assert!(err.to_string().contains("not allowed"), "{scheme} => {err}");
        }
        let err = plugin
            .upsert_entry(None, "Bad".into(), "bad".into(), "//evil.com".into())
            .unwrap_err();
        assert!(err.to_string().contains("local path"));
        let err = plugin
            .upsert_entry(None, "Bad".into(), "bad".into(), "example.com".into())
            .unwrap_err();
        assert!(err.to_string().contains("local path"));
        assert!(!path.exists());

        let created = plugin
            .upsert_entry(
                None,
                " Hello World ".into(),
                " Docs ".into(),
                " https://example.com/search?q={query} ".into(),
            )
            .unwrap();
        assert_eq!(created.len(), 4);
        let hello = created
            .iter()
            .find(|entry| entry.name == "Hello World")
            .unwrap();
        assert_eq!(hello.id, "hello-world");
        assert_eq!(hello.keyword, "docs");
        assert_eq!(hello.url_template, "https://example.com/search?q={query}");
        assert!(!path.with_file_name("quicklinks.json.tmp").exists());

        let again = plugin
            .upsert_entry(
                None,
                "Hello World".into(),
                "docs2".into(),
                "https://example.com/again".into(),
            )
            .unwrap();
        let second = again
            .iter()
            .find(|entry| entry.url_template == "https://example.com/again")
            .unwrap();
        assert_eq!(second.id, "hello-world-2");

        let err = plugin
            .upsert_entry(
                None,
                "Dup".into(),
                " Crate ".into(),
                "https://example.com/dup".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("already used"));
        let err = plugin
            .upsert_entry(
                None,
                "Spaced".into(),
                "spaced".into(),
                "https://example.com/a b".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("whitespace"));

        let updated = plugin
            .upsert_entry(
                Some("hello-world".into()),
                "Hello".into(),
                "docs".into(),
                "vscode://file/{raw_query}".into(),
            )
            .unwrap();
        let hello = updated
            .iter()
            .find(|entry| entry.id == "hello-world")
            .unwrap();
        assert_eq!(hello.name, "Hello");
        assert_eq!(hello.keyword, "docs");
        assert_eq!(hello.url_template, "vscode://file/{raw_query}");

        let inserted = plugin
            .upsert_entry(
                Some("custom_id".into()),
                "Custom".into(),
                "obs".into(),
                "obsidian://open?vault=notes".into(),
            )
            .unwrap();
        assert!(inserted.iter().any(|entry| {
            entry.id == "custom_id" && entry.url_template == "obsidian://open?vault=notes"
        }));
        plugin
            .upsert_entry(
                None,
                "Notes".into(),
                "note".into(),
                "~/notes/{raw_query}.md".into(),
            )
            .unwrap();
        plugin
            .upsert_entry(None, "Tmp".into(), "tmp".into(), "/tmp/{query}".into())
            .unwrap();
        plugin
            .upsert_entry(
                None,
                "Http".into(),
                "http".into(),
                "http://127.0.0.1:8080/{query}".into(),
            )
            .unwrap();

        let err = plugin
            .upsert_entry(
                Some("../nope".into()),
                "Bad".into(),
                "nope".into(),
                "https://example.com".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("invalid"));

        let symbol = plugin
            .upsert_entry(None, "链接".into(), String::new(), "/tmp/notes".into())
            .unwrap();
        assert!(symbol.iter().any(|entry| entry.id == "quicklink"));

        let before = std::fs::read(&path).unwrap();
        let err = plugin
            .upsert_entry(
                None,
                "Js".into(),
                "js".into(),
                "javascript:alert(document.domain)".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("javascript"));
        assert_eq!(std::fs::read(&path).unwrap(), before);

        let deleted = plugin.delete_entry("hello-world").unwrap();
        assert!(deleted.iter().all(|entry| entry.id != "hello-world"));
        let bytes = std::fs::read(&path).unwrap();
        assert!(plugin.delete_entry("missing").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        std::fs::write(&path, b"{").unwrap();
        let err = plugin
            .upsert_entry(
                None,
                "Keep".into(),
                "keep".into(),
                "https://example.com".into(),
            )
            .unwrap_err();
        assert!(err.to_string().contains("invalid"));
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
        assert!(plugin.delete_entry("npm").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
        assert!(plugin.list_entries().is_empty());
    }

    #[test]
    fn encodes_query_preserves_raw_query_and_builds_safe_bases() {
        assert_eq!(encode_query_component("Tokio_1.2-rc~"), "Tokio_1.2-rc~");
        assert_eq!(encode_query_component("a b"), "a%20b");
        assert_eq!(encode_query_component("a/b+c d"), "a%2Fb%2Bc%20d");
        assert_eq!(encode_query_component("a%20b"), "a%2520b");
        assert_eq!(encode_query_component("你好"), "%E4%BD%A0%E5%A5%BD");
        assert_eq!(
            expand_placeholders("https://example.com/{raw_query}", "{query}", "%7Bquery%7D"),
            "https://example.com/{query}"
        );
        assert_eq!(
            expand_placeholders("https://example.com/{raw_query}?q={query}", "a b", "a%20b"),
            "https://example.com/a b?q=a%20b"
        );
        assert_eq!(
            url_base("https://crates.io/search?q={query}"),
            "https://crates.io/search"
        );
        assert_eq!(
            url_base("https://developer.mozilla.org/en-US/search?q={query}"),
            "https://developer.mozilla.org/en-US/search"
        );
        assert_eq!(
            url_base("https://github.com/{query}"),
            "https://github.com/"
        );
        assert_eq!(
            url_base("https://example.com/search?q={query}&x={raw_query}"),
            "https://example.com/search"
        );
        assert_eq!(
            resolve_bare("~/notes/{raw_query}.md").value,
            joined_home("notes/")
        );
        assert!(resolve_bare("~/notes/{raw_query}.md").is_path);
        assert!(!resolve_bare("vscode://file/{raw_query}").is_path);
    }

    #[tokio::test]
    async fn global_keyword_hits_and_ql_list_filters() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = QuicklinksPlugin::new(dir.path().to_path_buf());
        let cancel = CancellationToken::new();
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            plugin
                .run_query(&ctx(None, "crate tokio"), &cancelled)
                .await
                .is_empty()
        );

        plugin
            .upsert_entry(
                None,
                "Example".into(),
                "ex".into(),
                "https://example.com/{raw_query}?q={query}".into(),
            )
            .unwrap();
        plugin
            .upsert_entry(
                None,
                "Code".into(),
                "code".into(),
                "vscode://file/{raw_query}".into(),
            )
            .unwrap();
        plugin
            .upsert_entry(
                None,
                "Note".into(),
                "note".into(),
                "~/notes/{raw_query}.md".into(),
            )
            .unwrap();
        plugin
            .upsert_entry(None, "Tmp".into(), "tmp".into(), "/tmp/{query}".into())
            .unwrap();

        let crate_hit = plugin.run_query(&ctx(None, "crate tokio"), &cancel).await;
        assert_eq!(crate_hit.len(), 1);
        assert_eq!(crate_hit[0].title, "Crates.io");
        assert_eq!(crate_hit[0].score, DIRECT_SCORE);
        assert_eq!(open_url(&crate_hit[0]), "https://crates.io/search?q=tokio");
        assert_eq!(crate_hit[0].secondary_actions[0].label, "Copy URL");
        match &crate_hit[0].secondary_actions[0].action {
            ItemAction::CopyText { text } => assert_eq!(text, "https://crates.io/search?q=tokio"),
            other => panic!("expected CopyText, got {other:?}"),
        }

        let encoded = plugin
            .run_query(&ctx(None, "crate serde async"), &cancel)
            .await;
        assert_eq!(
            open_url(&encoded[0]),
            "https://crates.io/search?q=serde%20async"
        );
        let npm = plugin
            .run_query(&ctx(None, "NPM hello world"), &cancel)
            .await;
        assert_eq!(
            open_url(&npm[0]),
            "https://www.npmjs.com/search?q=hello%20world"
        );
        let unicode = plugin.run_query(&ctx(None, "npm 你好"), &cancel).await;
        assert_eq!(
            open_url(&unicode[0]),
            "https://www.npmjs.com/search?q=%E4%BD%A0%E5%A5%BD"
        );
        assert!(
            plugin
                .run_query(&ctx(None, "crates tokio"), &cancel)
                .await
                .is_empty()
        );
        assert!(
            plugin
                .run_query(&ctx(None, "no-such"), &cancel)
                .await
                .is_empty()
        );

        let mdn = plugin.run_query(&ctx(None, "mdn PROJ-123"), &cancel).await;
        assert_eq!(
            open_url(&mdn[0]),
            "https://developer.mozilla.org/en-US/search?q=PROJ-123"
        );
        let bare_name = plugin.run_query(&ctx(None, "Crates.io"), &cancel).await;
        assert_eq!(bare_name.len(), 1);
        assert_eq!(bare_name[0].score, EXACT_SCORE);
        assert_eq!(open_url(&bare_name[0]), "https://crates.io/search");
        assert!(bare_name[0].subtitle.contains("{query}"));
        assert!(bare_name[0].subtitle.contains("crate"));
        let bare_keyword = plugin.run_query(&ctx(None, "mdn"), &cancel).await;
        assert_eq!(
            open_url(&bare_keyword[0]),
            "https://developer.mozilla.org/en-US/search"
        );

        let mixed = plugin.run_query(&ctx(None, "ex a/b+c d"), &cancel).await;
        assert_eq!(
            open_url(&mixed[0]),
            "https://example.com/a/b+c d?q=a%2Fb%2Bc%20d"
        );
        let code = plugin
            .run_query(&ctx(None, "code /tmp/main.rs"), &cancel)
            .await;
        assert_eq!(open_url(&code[0]), "vscode://file//tmp/main.rs");
        assert_eq!(code[0].secondary_actions[0].label, "Copy URL");

        let note = plugin
            .run_query(&ctx(None, "note Sprint Plan"), &cancel)
            .await;
        assert_eq!(open_path(&note[0]), joined_home("notes/Sprint Plan.md"));
        assert_eq!(note[0].path.as_deref(), Some(open_path(&note[0])));
        assert_eq!(note[0].secondary_actions[0].label, "Copy Path");
        match &note[0].secondary_actions[0].action {
            ItemAction::CopyPath { path } => assert_eq!(path, open_path(&note[0])),
            other => panic!("expected CopyPath, got {other:?}"),
        }
        let tmp = plugin.run_query(&ctx(None, "tmp a b"), &cancel).await;
        assert_eq!(open_path(&tmp[0]), "/tmp/a%20b");

        let listed = plugin.run_query(&ctx(Some("ql"), ""), &cancel).await;
        assert!(listed.len() >= 3);
        let crates = listed
            .iter()
            .find(|item| item.title == "Crates.io")
            .unwrap();
        assert_eq!(open_url(crates), "https://crates.io/search");
        assert!(
            crates
                .subtitle
                .contains("https://crates.io/search?q={query}")
        );
        assert_eq!(crates.secondary_actions[0].label, "Copy URL");

        let upper = plugin.run_query(&ctx(Some("QL"), ""), &cancel).await;
        assert_eq!(upper.len(), listed.len());

        let npm_only = plugin.run_query(&ctx(Some("ql"), "npmjs"), &cancel).await;
        assert_eq!(npm_only.len(), 1);
        assert_eq!(npm_only[0].title, "npm");
        let mdn_only = plugin.run_query(&ctx(Some("ql"), "mozilla"), &cancel).await;
        assert_eq!(mdn_only.len(), 1);
        assert_eq!(mdn_only[0].title, "MDN Docs");
        assert!(mdn_only[0].subtitle.contains("{query}"));

        std::fs::write(plugin.file_path(), b"{").unwrap();
        let invalid = plugin.run_query(&ctx(Some("ql"), ""), &cancel).await;
        assert_eq!(invalid.len(), 1);
        assert!(invalid[0].title.contains("invalid"));
        assert!(invalid[0].subtitle.contains("unchanged"));
        assert_eq!(std::fs::read(plugin.file_path()).unwrap(), b"{");
    }
}
