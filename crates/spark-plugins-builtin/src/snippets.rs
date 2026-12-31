//! Saved snippets with dynamic `{date}`, `{time}`, `{datetime}`, and `{uuid}` expansion.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;

use serde::{Deserialize, Serialize};
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "snippets",
    name: "Snippets",
    description: "Expand and paste saved text snippets",
    trigger: "snip",
    icon_key: "snippet",
    accent_hex: "#BF5AF2",
    category: "Productivity",
    placeholder: "Search snippets",
    debounce_ms: 16,
};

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

#[derive(Clone)]
pub(crate) struct SnippetsPlugin {
    config_dir: PathBuf,
    io: Arc<Mutex<()>>,
}

impl SnippetsPlugin {
    pub(crate) fn new(config_dir: PathBuf, io: Arc<Mutex<()>>) -> Self {
        Self { config_dir, io }
    }

    fn file_path(&self) -> PathBuf {
        stored_file_path(&self.config_dir)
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
            load_snippets(&path)
        })
        .await
        .unwrap_or(LoadResult::Empty);
        if cancel.is_cancelled() {
            return Vec::new();
        }
        match loaded {
            LoadResult::Ready(snippets) => {
                let clock = current_clock();
                let uuid = uuid_v4();
                items_from_snippets(&snippets, util::search_text(ctx), &clock, &uuid)
            }
            LoadResult::Invalid => vec![guide_item(
                "snippets.json is invalid",
                "Fix the file in the Spark config directory. It was left unchanged.",
            )],
            LoadResult::Empty => Vec::new(),
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "expand" {
            anyhow::bail!("unsupported snippets action `{action_id}`");
        }
        let path = self.file_path();
        let snippet = {
            let _guard = util::lock(&self.io);
            let snippets = match load_snippets(&path) {
                LoadResult::Ready(snippets) => snippets,
                LoadResult::Invalid => anyhow::bail!("snippets.json is invalid"),
                LoadResult::Empty => anyhow::bail!("snippet `{payload}` was not found"),
            };
            snippets
                .into_iter()
                .find(|snippet| snippet.id == payload)
                .with_context(|| format!("snippet `{payload}` was not found"))?
        };
        let clock = current_clock();
        let expanded = expand_snippet(
            &snippet.body,
            &clock.date,
            &clock.time,
            &clock.datetime,
            &uuid_v4(),
        );
        Ok(PluginActionOutcome {
            close_launcher: true,
            toast: Some(format!("Copied {}", snippet.name)),
            copy_text: Some(expanded),
            ..PluginActionOutcome::default()
        })
    }
}

impl BuiltinPlugin for SnippetsPlugin {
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
    Ready(Vec<SnippetEntry>),
    Invalid,
    Empty,
}

fn load_snippets(path: &Path) -> LoadResult {
    if !path.exists() {
        let snippets = default_snippets();
        match serde_json::to_vec_pretty(&SnippetFile {
            snippets: snippets.clone(),
        }) {
            Ok(bytes) => match util::write_atomic(path, &bytes) {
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

struct ClockParts {
    date: String,
    time: String,
    datetime: String,
}

pub(crate) fn expand_snippet(
    body: &str,
    date: &str,
    time: &str,
    datetime: &str,
    uuid: &str,
) -> String {
    body.replace("{datetime}", datetime)
        .replace("{date}", date)
        .replace("{time}", time)
        .replace("{uuid}", uuid)
}

pub(crate) fn unix_to_utc_datetime(unix: i64) -> (String, String, String) {
    let days = unix.div_euclid(86_400);
    let secs = unix.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3_600;
    let minute = (secs % 3_600) / 60;
    let second = secs % 60;
    let date = format!("{year:04}-{month:02}-{day:02}");
    let time = format!("{hour:02}:{minute:02}:{second:02}");
    let datetime = format!("{date} {time}");
    (date, time, datetime)
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year as i32, month as u32, day as u32)
}

fn current_clock() -> ClockParts {
    if let Some(parts) = date_command_parts() {
        return parts;
    }
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let (date, time, datetime) = unix_to_utc_datetime(unix);
    ClockParts {
        date,
        time,
        datetime,
    }
}

fn date_command_parts() -> Option<ClockParts> {
    let output = std::process::Command::new("date")
        .args(["-u", "+%Y-%m-%d %H:%M:%S"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let mut pieces = text.split_whitespace();
    let date = pieces.next()?.to_owned();
    let time = pieces.next()?.to_owned();
    if date.len() != 10 || time.len() != 8 {
        return None;
    }
    let datetime = format!("{date} {time}");
    Some(ClockParts {
        date,
        time,
        datetime,
    })
}

pub(crate) fn uuid_v4() -> String {
    let mut bytes = [0_u8; 16];
    if !fill_urandom(&mut bytes) {
        fill_fallback(&mut bytes);
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

fn fill_urandom(bytes: &mut [u8; 16]) -> bool {
    let Ok(mut file) = std::fs::File::open("/dev/urandom") else {
        return false;
    };
    use std::io::Read;
    file.read_exact(bytes).is_ok()
}

fn fill_fallback(bytes: &mut [u8; 16]) {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mixed = nanos
        ^ u128::from(COUNTER.fetch_add(1, Ordering::Relaxed))
        ^ u128::from(std::process::id());
    bytes.copy_from_slice(&mixed.to_le_bytes());
}

pub(crate) fn stored_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(FILE_NAME)
}

pub(crate) fn list_entries(path: &Path) -> Vec<SnippetEntry> {
    if !path.exists() {
        return default_snippets();
    }
    match std::fs::read(path) {
        Ok(bytes) => decode_snippets(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn upsert_entry(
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

pub(crate) fn delete_entry(path: &Path, id: &str) -> anyhow::Result<Vec<SnippetEntry>> {
    let mut snippets = load_for_mutation(path)?;
    if !snippets.iter().any(|snippet| snippet.id == id) {
        anyhow::bail!("snippet `{id}` was not found");
    }
    snippets.retain(|snippet| snippet.id != id);
    write_entries(path, &snippets)?;
    Ok(snippets)
}

fn load_for_mutation(path: &Path) -> anyhow::Result<Vec<SnippetEntry>> {
    if !path.exists() {
        return Ok(default_snippets());
    }
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    decode_snippets(&bytes).context("snippets.json is invalid")
}

fn write_entries(path: &Path, snippets: &[SnippetEntry]) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&SnippetFile {
        snippets: snippets.to_vec(),
    })
    .context("encode snippets")?;
    util::write_atomic(path, &bytes)
}

fn normalize_keywords(keywords: Vec<String>) -> Vec<String> {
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

fn items_from_snippets(
    snippets: &[SnippetEntry],
    query: &str,
    clock: &ClockParts,
    uuid: &str,
) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for snippet in snippets {
        let expanded = expand_snippet(
            &snippet.body,
            &clock.date,
            &clock.time,
            &clock.datetime,
            uuid,
        );
        let keyword_blob = snippet.keywords.join(" ");
        let Some(score) = scorer.score(&[
            snippet.name.as_str(),
            keyword_blob.as_str(),
            snippet.body.as_str(),
            expanded.as_str(),
        ]) else {
            continue;
        };
        items.push(util::draft_item(ItemDraft {
            id: format!("snippets:{}", snippet.id),
            title: snippet.name.clone(),
            subtitle: util::truncate_chars(&expanded, 80),
            kind: ItemKind::Plugin,
            icon_key: "snippet".to_owned(),
            path: None,
            preview_text: Some(util::truncate_chars(&expanded, 240)),
            badge: Some("Snippet".to_owned()),
            score,
            primary: ItemAction::PasteText {
                text: expanded.clone(),
            },
            secondary: vec![util::named(
                "copy",
                "Copy Snippet",
                "⌘C",
                ItemAction::CopyText { text: expanded },
            )],
        }));
    }
    items
}

fn guide_item(title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: "snippets:invalid".to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "snippet".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Snippet".to_owned()),
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_placeholders_without_eating_datetime() {
        let expanded = expand_snippet(
            "{datetime} {date} {time} {uuid}",
            "2023-11-14",
            "22:13:20",
            "2023-11-14 22:13:20",
            "11111111-1111-4111-8111-111111111111",
        );
        assert_eq!(
            expanded,
            "2023-11-14 22:13:20 2023-11-14 22:13:20 11111111-1111-4111-8111-111111111111"
        );
        assert_eq!(
            unix_to_utc_datetime(0),
            (
                "1970-01-01".to_owned(),
                "00:00:00".to_owned(),
                "1970-01-01 00:00:00".to_owned(),
            )
        );
        assert_eq!(
            unix_to_utc_datetime(1_700_000_000),
            (
                "2023-11-14".to_owned(),
                "22:13:20".to_owned(),
                "2023-11-14 22:13:20".to_owned(),
            )
        );
    }

    #[test]
    fn seeds_six_defaults_and_does_not_overwrite() {
        let dir = std::env::temp_dir().join(format!(
            "spark-snip-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let LoadResult::Ready(snippets) = load_snippets(&path) else {
            panic!("expected seed");
        };
        assert_eq!(snippets.len(), 6);
        let ids: Vec<_> = snippets.iter().map(|snippet| snippet.id.as_str()).collect();
        assert_eq!(ids, ["date", "now", "uuid", "shrug", "lgtm", "codeblock"]);
        assert_eq!(snippets[3].body, "¯\\_(ツ)_/¯");
        let custom = SnippetFile {
            snippets: vec![snippet("hi", "Hello", &["hi"], "hello")],
        };
        let bytes = serde_json::to_vec_pretty(&custom).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let LoadResult::Ready(snippets) = load_snippets(&path) else {
            panic!("expected custom");
        };
        assert_eq!(snippets.len(), 1);
        assert_eq!(snippets[0].id, "hi");
        std::fs::write(&path, b"{").unwrap();
        assert!(matches!(load_snippets(&path), LoadResult::Invalid));
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
        let uuid = uuid_v4();
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.as_bytes()[14], b'4');
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn crud_validates_creates_unique_ids_updates_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let err = upsert_entry(&path, None, "  ".into(), vec![], "body".into()).unwrap_err();
        assert!(err.to_string().contains("name"));
        let err = upsert_entry(&path, None, "Hello".into(), vec![], " \n ".into()).unwrap_err();
        assert!(err.to_string().contains("body"));
        assert!(!path.exists());

        let created = upsert_entry(
            &path,
            None,
            "Hello World".into(),
            vec![" hi ".into(), "HI".into(), " ".into(), "wave".into()],
            " hello ".into(),
        )
        .unwrap();
        assert_eq!(created.len(), 7);
        let hello = created
            .iter()
            .find(|snippet| snippet.name == "Hello World")
            .unwrap();
        assert_eq!(hello.id, "hello-world");
        assert_eq!(hello.body, "hello");
        assert_eq!(hello.keywords, vec!["hi".to_owned(), "wave".to_owned()]);
        let again =
            upsert_entry(&path, None, "Hello World".into(), vec![], "again".into()).unwrap();
        let second = again
            .iter()
            .find(|snippet| snippet.body == "again")
            .unwrap();
        assert_eq!(second.id, "hello-world-2");

        let updated = upsert_entry(
            &path,
            Some("hello-world".into()),
            "Hello".into(),
            vec!["yo".into()],
            "updated".into(),
        )
        .unwrap();
        let hello = updated
            .iter()
            .find(|snippet| snippet.id == "hello-world")
            .unwrap();
        assert_eq!(hello.name, "Hello");
        assert_eq!(hello.body, "updated");
        assert_eq!(hello.keywords, vec!["yo".to_owned()]);

        let inserted = upsert_entry(
            &path,
            Some("custom_id".into()),
            "Custom".into(),
            vec![],
            "custom body".into(),
        )
        .unwrap();
        assert!(inserted.iter().any(|snippet| snippet.id == "custom_id"));
        let err = upsert_entry(
            &path,
            Some("../nope".into()),
            "Bad".into(),
            vec![],
            "x".into(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("invalid"));

        let symbol = upsert_entry(&path, None, "日期".into(), vec![], "body".into()).unwrap();
        assert!(symbol.iter().any(|snippet| snippet.id == "snippet"));

        let deleted = delete_entry(&path, "hello-world").unwrap();
        assert!(deleted.iter().all(|snippet| snippet.id != "hello-world"));
        assert!(delete_entry(&path, "missing").is_err());
        let bytes = std::fs::read(&path).unwrap();
        assert!(delete_entry(&path, "missing").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        std::fs::write(&path, b"{").unwrap();
        let err = upsert_entry(&path, None, "Keep".into(), vec![], "safe".into()).unwrap_err();
        assert!(err.to_string().contains("invalid"));
        assert_eq!(std::fs::read(&path).unwrap(), b"{");
        assert!(list_entries(&path).is_empty());
        assert!(stored_file_path(dir.path()).ends_with(FILE_NAME));
    }
}
