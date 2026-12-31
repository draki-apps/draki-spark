//! Saved snippets with `{date}`, `{time}`, `{datetime}`, `{clipboard}`, and `{uuid}`
//! expansion, plus interactive `${1:Default}` / `$1` / `$0` placeholders.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
                let clipboard = read_clipboard_text();
                items_from_snippets(
                    &snippets,
                    util::search_text(ctx),
                    &clock,
                    &uuid,
                    clipboard.as_deref(),
                )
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
        if action_id != "expand" && action_id != "fill" {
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
        let clipboard = read_clipboard_text();
        // `fill` is the interactive sheet action. Invoking it directly, with no
        // host UI, expands every placeholder to its default.
        let expanded = expand_body(
            &snippet.body,
            &HashMap::new(),
            clipboard.as_deref(),
            &clock,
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

/// One interactive tab stop parsed from a snippet body.
///
/// Index `0` is the final cursor marker and is never returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetPlaceholder {
    pub index: u32,
    pub label: String,
    pub default_value: String,
}

/// Numbered placeholders in ascending index order.
///
/// Repeated indexes collapse to one field. The first non-empty default becomes
/// both `default_value` and `label`; an empty stop is labeled `Field N`.
pub fn parse_snippet_placeholders(body: &str) -> Vec<SnippetPlaceholder> {
    let mut found = BTreeMap::<u32, SnippetPlaceholder>::new();
    for piece in template_pieces(body) {
        let TemplatePiece::Stop {
            index,
            default_text,
        } = piece
        else {
            continue;
        };
        if index == 0 {
            continue;
        }
        let default_value = unescape_dollars(default_text);
        let label = if default_value.is_empty() {
            format!("Field {index}")
        } else {
            default_value.clone()
        };
        match found.get_mut(&index) {
            Some(existing) if existing.default_value.is_empty() && !default_value.is_empty() => {
                existing.default_value = default_value;
                existing.label = label;
            }
            Some(_) => {}
            None => {
                found.insert(
                    index,
                    SnippetPlaceholder {
                        index,
                        label,
                        default_value,
                    },
                );
            }
        }
    }
    found.into_values().collect()
}

/// True when the body has at least one interactive placeholder (`$1`, `${2}`, `${1:Name}`).
///
/// `$0` / `${0}` and escaped `\$` do not count.
pub fn has_snippet_placeholders(body: &str) -> bool {
    !parse_snippet_placeholders(body).is_empty()
}

/// Renders a snippet body.
///
/// Placeholder values override defaults. Missing indexes fall back to the
/// default written in the template. `$0` / `${0}` are removed, `\$` becomes
/// `$`, and `{date}` / `{time}` / `{datetime}` / `{clipboard}` / `{uuid}` expand.
pub fn render_snippet_with_values(
    body: &str,
    values: &HashMap<u32, String>,
    clipboard: Option<&str>,
) -> String {
    let clock = current_clock();
    expand_body(body, values, clipboard, &clock, &uuid_v4())
}

fn expand_body(
    body: &str,
    values: &HashMap<u32, String>,
    clipboard: Option<&str>,
    clock: &ClockParts,
    uuid: &str,
) -> String {
    let substituted = substitute_placeholders(body, values);
    expand_snippet(
        &substituted,
        &clock.date,
        &clock.time,
        &clock.datetime,
        uuid,
    )
    .replace("{clipboard}", clipboard.unwrap_or(""))
}

fn substitute_placeholders(body: &str, values: &HashMap<u32, String>) -> String {
    let mut rendered = String::with_capacity(body.len());
    for piece in template_pieces(body) {
        match piece {
            TemplatePiece::Text(text) => rendered.push_str(text),
            TemplatePiece::Dollar => rendered.push('$'),
            TemplatePiece::Stop {
                index,
                default_text,
            } => {
                if index == 0 {
                    continue;
                }
                if let Some(value) = values.get(&index) {
                    rendered.push_str(value);
                } else {
                    rendered.push_str(&unescape_dollars(default_text));
                }
            }
        }
    }
    rendered
}

enum TemplatePiece<'a> {
    Text(&'a str),
    Dollar,
    Stop { index: u32, default_text: &'a str },
}

fn template_pieces(body: &str) -> Vec<TemplatePiece<'_>> {
    let bytes = body.as_bytes();
    let mut pieces = Vec::new();
    let mut index = 0;
    let mut text_start = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\' && index + 1 < bytes.len() && bytes[index + 1] == b'$' {
            if text_start < index {
                pieces.push(TemplatePiece::Text(&body[text_start..index]));
            }
            pieces.push(TemplatePiece::Dollar);
            index += 2;
            text_start = index;
            continue;
        }
        if bytes[index] == b'$'
            && let Some((next, stop, default_range)) = parse_tabstop(body, index)
        {
            if text_start < index {
                pieces.push(TemplatePiece::Text(&body[text_start..index]));
            }
            pieces.push(TemplatePiece::Stop {
                index: stop,
                default_text: &body[default_range],
            });
            index = next;
            text_start = index;
            continue;
        }
        index += 1;
    }
    if text_start < body.len() {
        pieces.push(TemplatePiece::Text(&body[text_start..]));
    }
    pieces
}

fn parse_tabstop(body: &str, dollar_at: usize) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let next = dollar_at + 1;
    if next >= bytes.len() {
        return None;
    }
    if bytes[next] == b'{' {
        return parse_braced_tabstop(body, dollar_at);
    }
    let (end, index) = parse_tabstop_number(bytes, next)?;
    Some((end, index, end..end))
}

fn parse_braced_tabstop(
    body: &str,
    dollar_at: usize,
) -> Option<(usize, u32, std::ops::Range<usize>)> {
    let bytes = body.as_bytes();
    let number_at = dollar_at + 2;
    let (mut cursor, index) = parse_tabstop_number(bytes, number_at)?;
    if cursor >= bytes.len() {
        return None;
    }
    if bytes[cursor] == b'}' {
        return Some((cursor + 1, index, cursor..cursor));
    }
    if bytes[cursor] != b':' {
        return None;
    }
    cursor += 1;
    let default_start = cursor;
    let mut depth = 1usize;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' && cursor + 1 < bytes.len() && bytes[cursor + 1] == b'$' {
            cursor += 2;
            continue;
        }
        if bytes[cursor] == b'{' {
            depth += 1;
        } else if bytes[cursor] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((cursor + 1, index, default_start..cursor));
            }
        }
        cursor += 1;
    }
    None
}

fn parse_tabstop_number(bytes: &[u8], start: usize) -> Option<(usize, u32)> {
    if start >= bytes.len() || !bytes[start].is_ascii_digit() {
        return None;
    }
    let mut cursor = start;
    let mut index = 0u32;
    while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
        let digit = u32::from(bytes[cursor] - b'0');
        index = index.checked_mul(10)?.checked_add(digit)?;
        cursor += 1;
    }
    Some((cursor, index))
}

fn unescape_dollars(text: &str) -> String {
    if !text.contains("\\$") {
        return text.to_owned();
    }
    let mut rendered = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(found) = rest.find("\\$") {
        rendered.push_str(&rest[..found]);
        rendered.push('$');
        rest = &rest[found + 2..];
    }
    rendered.push_str(rest);
    rendered
}

fn read_clipboard_text() -> Option<String> {
    for (program, args) in clipboard_commands() {
        if let Some(text) = command_output_timeout(program, args, Duration::from_millis(250)) {
            let cleaned = text.trim_matches('\0');
            if !cleaned.is_empty() {
                return Some(cleaned.to_owned());
            }
        }
    }
    None
}

fn clipboard_commands() -> &'static [(&'static str, &'static [&'static str])] {
    #[cfg(target_os = "macos")]
    {
        &[("pbpaste", &[])]
    }
    #[cfg(target_os = "windows")]
    {
        &[(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-Clipboard -Raw",
            ],
        )]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("xsel", &["--clipboard", "--output"]),
        ]
    }
    #[cfg(not(any(unix, windows)))]
    {
        &[]
    }
}

fn command_output_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::thread;

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stdout.read_to_end(&mut output);
        output
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    };
    let bytes = reader.join().ok()?;
    if !status.is_some_and(|status| status.success()) {
        return None;
    }
    String::from_utf8(bytes).ok()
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
    clipboard: Option<&str>,
) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for snippet in snippets {
        let expanded = expand_body(&snippet.body, &HashMap::new(), clipboard, clock, uuid);
        let interactive = has_snippet_placeholders(&snippet.body);
        let keyword_blob = snippet.keywords.join(" ");
        let Some(score) = scorer.score(&[
            snippet.name.as_str(),
            keyword_blob.as_str(),
            snippet.body.as_str(),
            expanded.as_str(),
        ]) else {
            continue;
        };
        let primary = if interactive {
            ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "fill".to_owned(),
                payload: snippet.id.clone(),
            }
        } else {
            ItemAction::PasteText {
                text: expanded.clone(),
            }
        };
        items.push(util::draft_item(ItemDraft {
            id: format!("snippets:{}", snippet.id),
            title: snippet.name.clone(),
            subtitle: util::truncate_chars(&expanded, 80),
            kind: ItemKind::Plugin,
            icon_key: "snippet".to_owned(),
            path: None,
            preview_text: Some(util::truncate_chars(&expanded, 240)),
            badge: Some(if interactive {
                "Fill…".to_owned()
            } else {
                "Snippet".to_owned()
            }),
            score,
            primary,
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

    #[test]
    fn parses_sorts_and_dedupes_interactive_placeholders() {
        let placeholders = parse_snippet_placeholders(
            r"Hello ${1:Name}, welcome back ${1:Other} $2 ${3} ${0:cursor} $0 \$1",
        );
        assert_eq!(
            placeholders,
            vec![
                SnippetPlaceholder {
                    index: 1,
                    label: "Name".to_owned(),
                    default_value: "Name".to_owned(),
                },
                SnippetPlaceholder {
                    index: 2,
                    label: "Field 2".to_owned(),
                    default_value: String::new(),
                },
                SnippetPlaceholder {
                    index: 3,
                    label: "Field 3".to_owned(),
                    default_value: String::new(),
                },
            ]
        );
        let upgraded = parse_snippet_placeholders("$1 then ${1:Later} and ${10:Ten}");
        assert_eq!(upgraded[0].index, 1);
        assert_eq!(upgraded[0].default_value, "Later");
        assert_eq!(upgraded[0].label, "Later");
        assert_eq!(upgraded[1].index, 10);
        assert_eq!(upgraded[1].default_value, "Ten");
        assert!(!has_snippet_placeholders("plain {date} $0 ${0}"));
        assert!(!has_snippet_placeholders(r"cost \$1"));
        assert!(has_snippet_placeholders("${2}"));
        assert!(has_snippet_placeholders("$1"));
    }

    #[test]
    fn renders_values_defaults_cursor_escapes_and_live_tokens() {
        let mut values = HashMap::new();
        values.insert(1, "Ada".to_owned());
        let rendered = render_snippet_with_values(
            r"Hello ${1:Name}, welcome back ${1:Name}!$0 {clipboard} {date} \$",
            &values,
            Some("pb"),
        );
        assert!(
            rendered.starts_with("Hello Ada, welcome back Ada! pb "),
            "{rendered}"
        );
        assert!(rendered.ends_with(" $"), "{rendered}");
        assert!(!rendered.contains("$0"), "{rendered}");
        assert!(!rendered.contains("{clipboard}"), "{rendered}");
        assert!(!rendered.contains("{date}"), "{rendered}");
        let date = rendered.trim_end().rsplit(' ').nth(1).unwrap_or("");
        assert_eq!(date.len(), 10, "{rendered}");
        assert_eq!(date.as_bytes()[4], b'-');
        assert_eq!(date.as_bytes()[7], b'-');

        let defaults = render_snippet_with_values("${1:A} ${1:B} $2", &HashMap::new(), None);
        assert_eq!(defaults, "A B ");
        let filled = render_snippet_with_values(
            "${1:A} ${1:B}",
            &HashMap::from([(1, "A".to_owned())]),
            None,
        );
        assert_eq!(filled, "A A");
        assert_eq!(
            render_snippet_with_values("[{clipboard}]", &HashMap::new(), None),
            "[]"
        );
        assert_eq!(
            render_snippet_with_values(r"\$1", &HashMap::new(), None),
            "$1"
        );

        let clock = ClockParts {
            date: "2020-01-02".to_owned(),
            time: "03:04:05".to_owned(),
            datetime: "2020-01-02 03:04:05".to_owned(),
        };
        let interactive = items_from_snippets(
            &[snippet("hi", "Hi", &["yo"], "Yo ${1:Name} {date}")],
            "",
            &clock,
            "uuid-fixed",
            None,
        );
        assert_eq!(interactive[0].badge.as_deref(), Some("Fill…"));
        assert_eq!(interactive[0].subtitle, "Yo Name 2020-01-02");
        match &interactive[0].primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "snippets");
                assert_eq!(action_id, "fill");
                assert_eq!(payload, "hi");
            }
            other => panic!("expected fill action, got {other:?}"),
        }

        let plain = items_from_snippets(
            &[snippet("d", "Date", &[], "{date} {clipboard}")],
            "",
            &clock,
            "uuid-fixed",
            Some("clip"),
        );
        assert_eq!(plain[0].badge.as_deref(), Some("Snippet"));
        assert!(matches!(
            &plain[0].primary_action,
            ItemAction::PasteText { text } if text == "2020-01-02 clip"
        ));
    }

    #[tokio::test]
    async fn fill_execute_expands_defaults_without_the_sheet() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        upsert_entry(
            &path,
            Some("hello".into()),
            "Hello".into(),
            vec![],
            "Hello ${1:Ada}!$0".into(),
        )
        .unwrap();
        let plugin = SnippetsPlugin::new(dir.path().to_path_buf(), Arc::new(Mutex::new(())));
        let cancel = CancellationToken::new();
        let outcome = plugin
            .run_execute("fill", "hello", &cancel)
            .await
            .expect("fill defaults");
        assert!(outcome.close_launcher);
        assert_eq!(outcome.copy_text.as_deref(), Some("Hello Ada!"));
        let err = plugin
            .run_execute("nope", "hello", &cancel)
            .await
            .expect_err("unknown action");
        assert!(err.to_string().contains("unsupported snippets action"));
    }
}
