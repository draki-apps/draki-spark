//! Streaming file hashes and Base64 for the Hash & Base64 builtin plugin.

#![cfg_attr(not(test), allow(dead_code))]

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Context;
use crown::core::Update;
use crown::hash::Hash as DigestHash;
use crown::hash::{Blake2b256, Sha256, Sha512, Sm3};
use crown::hazmat::hash::Sha1;
use crown::legacy::hash::md5::Md5;
use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

const STREAM_CHUNK: usize = 64 * 1024;

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "hash-tools",
    name: "Hash & Base64",
    description: "Stream file hashes, verify checksums, and encode Base64",
    trigger: "hash",
    icon_key: "hash",
    accent_hex: "#8B5CF6",
    category: "Developer",
    placeholder: "Text, file path, checksum, or Base64",
    debounce_ms: 0,
};

const ALGO_LIST: [Algo; 6] = [
    Algo::Sha256,
    Algo::Md5,
    Algo::Sha1,
    Algo::Sha512,
    Algo::Blake2b256,
    Algo::Sm3,
];

const COMMANDS: &[(&str, Cmd)] = &[
    ("base64", Cmd::Base64),
    ("blake2b-256", Cmd::Blake2),
    ("blake2b256", Cmd::Blake2),
    ("blake2b", Cmd::Blake2),
    ("blake2", Cmd::Blake2),
    ("sha256", Cmd::Sha256),
    ("sha512", Cmd::Sha512),
    ("sha1", Cmd::Sha1),
    ("md5", Cmd::Md5),
    ("sm3", Cmd::Sm3),
    ("b64", Cmd::B64),
    ("hash", Cmd::Hash),
];

/// Size and dwell gates for automatic file hashing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashThresholdConfig {
    pub small_max_bytes: u64,
    pub small_dwell_ms: u64,
    pub medium_max_bytes: u64,
    pub medium_dwell_ms: u64,
    pub base64_max_bytes: u64,
}

impl Default for HashThresholdConfig {
    fn default() -> Self {
        Self {
            small_max_bytes: 16 * 1024 * 1024,
            small_dwell_ms: 200,
            medium_max_bytes: 256 * 1024 * 1024,
            medium_dwell_ms: 1000,
            base64_max_bytes: 256 * 1024,
        }
    }
}

/// Whether a file should be hashed automatically after a dwell, or only on Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileHashPolicy {
    AutoAfterDwell(Duration),
    ExplicitOnly,
}

/// Classify `size_bytes` into the 3-tier auto-hash policy.
pub fn dwell_policy(size_bytes: u64, cfg: &HashThresholdConfig) -> FileHashPolicy {
    if size_bytes <= cfg.small_max_bytes {
        FileHashPolicy::AutoAfterDwell(Duration::from_millis(cfg.small_dwell_ms))
    } else if size_bytes <= cfg.medium_max_bytes {
        FileHashPolicy::AutoAfterDwell(Duration::from_millis(cfg.medium_dwell_ms))
    } else {
        FileHashPolicy::ExplicitOnly
    }
}

/// Lowercase hex digests for every supported algorithm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDigests {
    pub sha256: String,
    pub md5: String,
    pub sha1: String,
    pub sha512: String,
    pub blake2b256: String,
    pub sm3: String,
}

impl FileDigests {
    fn get(&self, algo: Algo) -> &str {
        match algo {
            Algo::Sha256 | Algo::All => &self.sha256,
            Algo::Md5 => &self.md5,
            Algo::Sha1 => &self.sha1,
            Algo::Sha512 => &self.sha512,
            Algo::Blake2b256 => &self.blake2b256,
            Algo::Sm3 => &self.sm3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Algo {
    Sha256,
    Md5,
    Sha1,
    Sha512,
    Blake2b256,
    Sm3,
    All,
}

impl Algo {
    const fn label(self) -> &'static str {
        match self {
            Self::Sha256 => "SHA-256",
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha512 => "SHA-512",
            Self::Blake2b256 => "BLAKE2b-256",
            Self::Sm3 => "SM3",
            Self::All => "All Hashes",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Sha256 => "sha256",
            Self::Md5 => "md5",
            Self::Sha1 => "sha1",
            Self::Sha512 => "sha512",
            Self::Blake2b256 => "blake2b256",
            Self::Sm3 => "sm3",
            Self::All => "all",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Hash,
    B64,
    Base64,
    Sha256,
    Md5,
    Sha1,
    Sha512,
    Sm3,
    Blake2,
}

impl Cmd {
    const fn focus(self) -> Option<Algo> {
        match self {
            Self::Sha256 => Some(Algo::Sha256),
            Self::Md5 => Some(Algo::Md5),
            Self::Sha1 => Some(Algo::Sha1),
            Self::Sha512 => Some(Algo::Sha512),
            Self::Sm3 => Some(Algo::Sm3),
            Self::Blake2 => Some(Algo::Blake2b256),
            Self::Hash | Self::B64 | Self::Base64 => None,
        }
    }

    const fn is_base64(self) -> bool {
        matches!(self, Self::B64 | Self::Base64)
    }
}

enum Mode {
    Ignore,
    Hint {
        title: String,
        subtitle: String,
    },
    Base64 {
        input: String,
    },
    Text {
        input: String,
        focus: Option<Algo>,
    },
    File {
        path: PathBuf,
        expected: Option<String>,
        focus: Option<Algo>,
    },
}

struct CancelCtx<'a> {
    cancel: &'a CancellationToken,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    path: PathBuf,
    mtime_nanos: u128,
    len: u64,
}

struct FileStamp {
    key: CacheKey,
    name: String,
}

struct Running {
    sha256: Sha256,
    md5: Md5,
    sha1: Sha1,
    sha512: Sha512,
    blake2b256: Blake2b256,
    sm3: Sm3,
}

impl Running {
    fn new() -> Self {
        Self {
            sha256: Sha256::new(),
            md5: Md5::new(),
            sha1: Sha1::new(),
            sha512: Sha512::new(),
            blake2b256: Blake2b256::new(),
            sm3: Sm3::new(),
        }
    }

    fn update(&mut self, chunk: &[u8]) {
        self.sha256.update(chunk);
        self.md5.update(chunk);
        self.sha1.update(chunk);
        self.sha512.update(chunk);
        self.blake2b256.update(chunk);
        self.sm3.update(chunk);
    }

    fn finish(self) -> FileDigests {
        FileDigests {
            sha256: hex_encode(self.sha256.finalize()),
            md5: hex_encode(self.md5.finalize()),
            sha1: hex_encode(self.sha1.finalize()),
            sha512: hex_encode(self.sha512.finalize()),
            blake2b256: hex_encode(self.blake2b256.finalize()),
            sm3: hex_encode(self.sm3.finalize()),
        }
    }
}

/// Global shorthand routing: algo/base64 commands, likely Base64, or checksum hex.
pub fn matches_global_query(query: &str) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return false;
    }
    if match_command(query).is_some() || is_checksum_hex(query) {
        return true;
    }
    looks_like_base64(query)
}

/// Hash & Base64 plugin. Selected files are pushed by the host context provider.
pub struct HashToolsPlugin {
    active_files: Mutex<Vec<PathBuf>>,
    config: HashThresholdConfig,
    cache: Mutex<HashMap<CacheKey, FileDigests>>,
}

impl Default for HashToolsPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl HashToolsPlugin {
    pub fn new() -> Self {
        Self::with_config(HashThresholdConfig::default())
    }

    pub fn with_config(config: HashThresholdConfig) -> Self {
        Self {
            active_files: Mutex::new(Vec::new()),
            config,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_selected_files(&self, files: Vec<PathBuf>) {
        *util::lock(&self.active_files) = files;
    }

    /// Untriggered routing for hash commands, Base64, or a checksum beside a file.
    pub fn matches_global(&self, query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return false;
        }
        if match_command(query).is_some() || looks_like_base64(query) {
            return true;
        }
        is_checksum_hex(query) && self.active_file().is_some()
    }

    pub(crate) async fn run_query(
        &self,
        query: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let mode = self.resolve_mode(query);
        let items = match mode {
            Mode::Ignore => return Vec::new(),
            Mode::Hint { title, subtitle } => vec![hint_row(&title, &subtitle)],
            Mode::Base64 { input } => base64_rows(&input),
            Mode::Text { input, focus } => text_rows(&input, focus),
            Mode::File {
                path,
                expected,
                focus,
            } => match self.file_items(path, expected, focus, cancel).await {
                Ok(items) => items,
                Err(err) => vec![hint_row(
                    "Unable to hash file",
                    &util::truncate_chars(&err.to_string(), 180),
                )],
            },
        };
        apply_limit(items, query.limit)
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
        let Some(algo) = parse_compute_action(action_id) else {
            anyhow::bail!("unsupported hash action `{action_id}`");
        };
        let path = PathBuf::from(payload);
        let stamp = stamp_file(&path)?;
        let ctx = CancelCtx { cancel };
        let hashed = hash_file_offthread(stamp.key.path.clone(), cancel.clone(), None).await?;
        let Some((digests, _)) = hashed else {
            anyhow::bail!("cancelled");
        };
        if ctx.cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        self.store_cache(stamp.key, digests.clone());
        let (label, text) = match algo {
            Algo::All => ("all hashes".to_owned(), format_digests(&digests)),
            other => (other.label().to_owned(), digests.get(other).to_owned()),
        };
        let toast_digest = if algo == Algo::All {
            digests.sha256.as_str()
        } else {
            text.as_str()
        };
        Ok(PluginActionOutcome {
            close_launcher: true,
            toast: Some(copied_toast(&label, toast_digest)),
            copy_text: Some(text),
            ..PluginActionOutcome::default()
        })
    }

    fn resolve_mode(&self, query: &QueryContext) -> Mode {
        match util::normalized_trigger(query) {
            Some(trigger) if !trigger.eq_ignore_ascii_case(META.trigger) => return Mode::Ignore,
            Some(_) => {
                let rest = util::search_text(query);
                return self.mode_from_command(Cmd::Hash, rest);
            }
            None => {}
        }
        let text = util::search_text(query);
        if text.is_empty() {
            return Mode::Ignore;
        }
        if let Some((cmd, rest)) = match_command(text) {
            return self.mode_from_command(cmd, rest);
        }
        if let Some(path) = self.active_file()
            && is_checksum_hex(text)
        {
            return Mode::File {
                path,
                expected: Some(text.to_owned()),
                focus: None,
            };
        }
        if looks_like_base64(text) {
            return Mode::Base64 {
                input: text.to_owned(),
            };
        }
        if is_checksum_hex(text) {
            return Mode::Text {
                input: text.to_owned(),
                focus: None,
            };
        }
        Mode::Ignore
    }

    fn mode_from_command(&self, cmd: Cmd, rest: &str) -> Mode {
        if cmd.is_base64() {
            if rest.is_empty() {
                return Mode::Hint {
                    title: "Enter text to encode or decode".to_owned(),
                    subtitle: "b64 <text> or base64 <text>".to_owned(),
                };
            }
            return Mode::Base64 {
                input: rest.to_owned(),
            };
        }
        let focus = cmd.focus();
        if rest.is_empty() {
            return if let Some(path) = self.active_file() {
                Mode::File {
                    path,
                    expected: None,
                    focus,
                }
            } else {
                Mode::Hint {
                    title: "Hash text or a file".to_owned(),
                    subtitle: "Type text, a checksum, or hash /path/to/file".to_owned(),
                }
            };
        }
        let (front, expected) = split_expected(rest);
        match classify_path(&front) {
            PathKind::File(path) => Mode::File {
                path,
                expected,
                focus,
            },
            PathKind::Missing(path) => Mode::Hint {
                title: "File not found".to_owned(),
                subtitle: path.display().to_string(),
            },
            PathKind::NotFile(path) => Mode::Hint {
                title: "Not a file".to_owned(),
                subtitle: path.display().to_string(),
            },
            PathKind::NotPath => {
                if expected.is_none()
                    && is_checksum_hex(rest)
                    && let Some(path) = self.active_file()
                {
                    return Mode::File {
                        path,
                        expected: Some(rest.to_owned()),
                        focus,
                    };
                }
                Mode::Text {
                    input: rest.to_owned(),
                    focus,
                }
            }
        }
    }

    fn active_file(&self) -> Option<PathBuf> {
        util::lock(&self.active_files)
            .iter()
            .find(|path| path.is_file())
            .cloned()
    }

    async fn file_items(
        &self,
        path: PathBuf,
        expected: Option<String>,
        focus: Option<Algo>,
        cancel: &CancellationToken,
    ) -> anyhow::Result<Vec<SearchItem>> {
        let ctx = CancelCtx { cancel };
        if ctx.cancel.is_cancelled() {
            return Ok(Vec::new());
        }
        let stamp = stamp_file(&path)?;
        if let Some(digests) = self.cached(&stamp.key) {
            let captured = read_for_base64(&stamp, self.config.base64_max_bytes);
            return Ok(digest_result_rows(
                &stamp,
                &digests,
                captured.as_deref(),
                expected.as_deref(),
                focus,
            ));
        }
        match dwell_policy(stamp.key.len, &self.config) {
            FileHashPolicy::ExplicitOnly if expected.is_none() => {
                return Ok(explicit_rows(&stamp));
            }
            FileHashPolicy::ExplicitOnly => {}
            FileHashPolicy::AutoAfterDwell(delay) => {
                tokio::select! {
                    biased;
                    _ = ctx.cancel.cancelled() => return Ok(vec![]),
                    _ = tokio::time::sleep(delay) => {}
                }
            }
        }
        if ctx.cancel.is_cancelled() {
            return Ok(Vec::new());
        }
        let capture_limit = (stamp.key.len <= self.config.base64_max_bytes)
            .then_some(usize::try_from(stamp.key.len).unwrap_or(usize::MAX));
        let hashed =
            hash_file_offthread(stamp.key.path.clone(), cancel.clone(), capture_limit).await?;
        let Some((digests, captured)) = hashed else {
            return Ok(Vec::new());
        };
        if ctx.cancel.is_cancelled() {
            return Ok(Vec::new());
        }
        self.store_cache(stamp.key.clone(), digests.clone());
        Ok(digest_result_rows(
            &stamp,
            &digests,
            captured.as_deref(),
            expected.as_deref(),
            focus,
        ))
    }

    fn cached(&self, key: &CacheKey) -> Option<FileDigests> {
        util::lock(&self.cache).get(key).cloned()
    }

    fn store_cache(&self, key: CacheKey, digests: FileDigests) {
        util::lock(&self.cache).insert(key, digests);
    }
}

impl BuiltinPlugin for HashToolsPlugin {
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

fn digest_bytes(data: &[u8]) -> FileDigests {
    let mut running = Running::new();
    running.update(data);
    running.finish()
}

fn hash_reader<R: Read>(
    inner: R,
    ctx: &CancelCtx<'_>,
    capture_limit: Option<usize>,
) -> anyhow::Result<Option<(FileDigests, Option<Vec<u8>>)>> {
    let mut reader = BufReader::with_capacity(STREAM_CHUNK, inner);
    let mut running = Running::new();
    let mut buf = [0u8; STREAM_CHUNK];
    let mut captured = capture_limit.map(|_| Vec::new());
    loop {
        if ctx.cancel.is_cancelled() {
            return Ok(None);
        }
        let n = read_chunk(&mut reader, &mut buf)?;
        if n == 0 {
            break;
        }
        let chunk = &buf[..n];
        running.update(chunk);
        if capture_limit.is_some_and(|limit| {
            captured
                .as_ref()
                .is_some_and(|stored| stored.len().saturating_add(n) > limit)
        }) {
            captured = None;
        } else if let Some(stored) = captured.as_mut()
            && capture_limit.is_some()
        {
            stored.extend_from_slice(chunk);
        }
    }
    if ctx.cancel.is_cancelled() {
        return Ok(None);
    }
    Ok(Some((running.finish(), captured)))
}

fn read_chunk<R: Read>(reader: &mut R, buf: &mut [u8]) -> anyhow::Result<usize> {
    loop {
        match reader.read(buf) {
            Ok(n) => return Ok(n),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
}

fn hash_file_at(
    path: &Path,
    ctx: &CancelCtx<'_>,
    capture_limit: Option<usize>,
) -> anyhow::Result<Option<(FileDigests, Option<Vec<u8>>)>> {
    let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    hash_reader(file, ctx, capture_limit)
}

async fn hash_file_offthread(
    path: PathBuf,
    cancel: CancellationToken,
    capture_limit: Option<usize>,
) -> anyhow::Result<Option<(FileDigests, Option<Vec<u8>>)>> {
    tokio::task::spawn_blocking(move || {
        let ctx = CancelCtx { cancel: &cancel };
        hash_file_at(&path, &ctx, capture_limit)
    })
    .await
    .context("hash task failed")?
}

fn stamp_file(path: &Path) -> anyhow::Result<FileStamp> {
    let meta = std::fs::metadata(path).with_context(|| format!("stat {}", path.display()))?;
    if !meta.is_file() {
        anyhow::bail!("{} is not a regular file", path.display());
    }
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let name = canonical
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| canonical.display().to_string());
    Ok(FileStamp {
        key: CacheKey {
            path: canonical,
            mtime_nanos,
            len: meta.len(),
        },
        name,
    })
}

fn read_for_base64(stamp: &FileStamp, max_bytes: u64) -> Option<Vec<u8>> {
    if stamp.key.len > max_bytes {
        return None;
    }
    std::fs::read(&stamp.key.path).ok()
}

fn explicit_rows(stamp: &FileStamp) -> Vec<SearchItem> {
    let mut rows = Vec::with_capacity(7);
    for algo in ALGO_LIST {
        rows.push(compute_row(stamp, algo));
    }
    rows.push(compute_row(stamp, Algo::All));
    rows
}

fn compute_row(stamp: &FileStamp, algo: Algo) -> SearchItem {
    let size = format_bytes(stamp.key.len);
    row(RowSpec {
        id: format!(
            "hash-tools:compute:{}:{}",
            algo.key(),
            stamp.key.path.display()
        ),
        title: format!("Compute {} · {} ({size})", algo.label(), stamp.name),
        subtitle: "Press Enter to stream this hash".to_owned(),
        badge: algo.key(),
        path: Some(stamp.key.path.display().to_string()),
        preview: None,
        action: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: format!("compute-{}", algo.key()),
            payload: stamp.key.path.display().to_string(),
        },
    })
}

fn digest_result_rows(
    stamp: &FileStamp,
    digests: &FileDigests,
    captured: Option<&[u8]>,
    expected: Option<&str>,
    focus: Option<Algo>,
) -> Vec<SearchItem> {
    let mut rows = Vec::new();
    if let Some(expected) = expected.filter(|value| is_checksum_hex(value)) {
        rows.push(verify_row(expected, digests, &stamp.key.path));
    }
    rows.extend(digest_rows(digests, focus, Some(&stamp.key.path)));
    if let Some(bytes) = captured {
        rows.extend(file_base64_rows(&stamp.name, &stamp.key.path, bytes));
    }
    rows
}

fn verify_row(expected: &str, digests: &FileDigests, path: &Path) -> SearchItem {
    let candidates: &[Algo] = match expected.len() {
        32 => &[Algo::Md5],
        40 => &[Algo::Sha1],
        64 => &[Algo::Sha256, Algo::Sm3, Algo::Blake2b256],
        128 => &[Algo::Sha512],
        _ => &[Algo::Sha256],
    };
    let matched = candidates
        .iter()
        .copied()
        .find(|algo| digests.get(*algo).eq_ignore_ascii_case(expected));
    let (verified, algo) = match matched {
        Some(algo) => (true, algo),
        None => (false, candidates[0]),
    };
    let mark = if verified { "✓" } else { "✗" };
    let word = if verified { "Verified" } else { "Mismatch" };
    let title = format!("{mark} Checksum {word} ({})", algo.label());
    row(RowSpec {
        id: format!("hash-tools:verify:{}:{}", algo.key(), path.display()),
        title,
        subtitle: format!("Compared with {}", path.display()),
        badge: if verified { "match" } else { "mismatch" },
        path: Some(path.display().to_string()),
        preview: Some(expected.to_owned()),
        action: ItemAction::CopyText {
            text: digests.get(algo).to_owned(),
        },
    })
}

fn digest_rows(digests: &FileDigests, focus: Option<Algo>, path: Option<&Path>) -> Vec<SearchItem> {
    let mut algos = ALGO_LIST.to_vec();
    if let Some(focus) = focus
        && let Some(pos) = algos.iter().position(|algo| *algo == focus)
    {
        let algo = algos.remove(pos);
        algos.insert(0, algo);
    }
    algos
        .into_iter()
        .map(|algo| {
            let digest = digests.get(algo).to_owned();
            row(RowSpec {
                id: format!(
                    "hash-tools:digest:{}:{}",
                    algo.key(),
                    path.map(|path| path.display().to_string())
                        .unwrap_or_else(|| "text".to_owned())
                ),
                title: algo.label().to_owned(),
                subtitle: digest.clone(),
                badge: algo.key(),
                path: path.map(|path| path.display().to_string()),
                preview: Some(digest.clone()),
                action: ItemAction::CopyText { text: digest },
            })
        })
        .collect()
}

fn text_rows(input: &str, focus: Option<Algo>) -> Vec<SearchItem> {
    let digests = digest_bytes(input.as_bytes());
    let decoded = decode_base64(input);
    let mut rows = Vec::new();
    if decoded.is_some() {
        rows.extend(base64_rows(input));
    }
    rows.extend(digest_rows(&digests, focus, None));
    if decoded.is_none() {
        rows.extend(base64_rows(input));
    }
    rows
}

fn base64_rows(input: &str) -> Vec<SearchItem> {
    let mut rows = Vec::new();
    if let Some(decoded) = decode_base64(input) {
        let (subtitle, copy) = preview_decoded(&decoded);
        rows.push(row(RowSpec {
            id: "hash-tools:b64:decode".to_owned(),
            title: "Base64 Decode".to_owned(),
            subtitle,
            badge: "b64",
            path: None,
            preview: Some(copy.clone()),
            action: ItemAction::CopyText { text: copy },
        }));
    }
    rows.push(encode_row(
        "hash-tools:b64:encode",
        "Base64 Encode",
        "b64",
        &encode_base64(input.as_bytes(), false),
    ));
    rows.push(encode_row(
        "hash-tools:b64:encode-url",
        "Base64 URL-Safe Encode",
        "b64url",
        &encode_base64(input.as_bytes(), true),
    ));
    rows
}

fn file_base64_rows(name: &str, path: &Path, bytes: &[u8]) -> Vec<SearchItem> {
    let mut rows = Vec::new();
    let encoded = encode_base64(bytes, false);
    rows.push(row(RowSpec {
        id: format!("hash-tools:file-b64:encode:{}", path.display()),
        title: "Base64 Encode File".to_owned(),
        subtitle: format!("{name} · {}", util::truncate_chars(&encoded, 80)),
        badge: "b64",
        path: Some(path.display().to_string()),
        preview: Some(encoded.clone()),
        action: ItemAction::CopyText { text: encoded },
    }));
    if let Ok(text) = std::str::from_utf8(bytes)
        && !text.trim().is_empty()
        && let Some(decoded) = decode_base64(text)
    {
        let (preview, copy) = preview_decoded(&decoded);
        rows.push(row(RowSpec {
            id: format!("hash-tools:file-b64:decode:{}", path.display()),
            title: "Base64 Decode File".to_owned(),
            subtitle: preview,
            badge: "b64",
            path: Some(path.display().to_string()),
            preview: Some(copy.clone()),
            action: ItemAction::CopyText { text: copy },
        }));
    }
    rows
}

fn encode_row(id: &str, title: &str, badge: &'static str, encoded: &str) -> SearchItem {
    row(RowSpec {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: util::truncate_chars(encoded, 80),
        badge,
        path: None,
        preview: Some(encoded.to_owned()),
        action: ItemAction::CopyText {
            text: encoded.to_owned(),
        },
    })
}

fn hint_row(title: &str, subtitle: &str) -> SearchItem {
    row(RowSpec {
        id: format!("hash-tools:hint:{title}"),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        badge: "hash",
        path: None,
        preview: None,
        action: ItemAction::CompleteQuery {
            query: "hash ".to_owned(),
        },
    })
}

struct RowSpec {
    id: String,
    title: String,
    subtitle: String,
    badge: &'static str,
    path: Option<String>,
    preview: Option<String>,
    action: ItemAction,
}

fn row(spec: RowSpec) -> SearchItem {
    util::draft_item(ItemDraft {
        id: spec.id,
        title: spec.title,
        subtitle: spec.subtitle,
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: spec.path,
        preview_text: spec.preview,
        badge: Some(spec.badge.to_owned()),
        score: 0,
        primary: spec.action,
        secondary: Vec::new(),
    })
}

fn apply_limit(mut items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
    let total = items.len() as i64;
    for (index, item) in items.iter_mut().enumerate() {
        item.score = (total - index as i64) * 10;
    }
    items.truncate(util::effective_limit(limit));
    items
}

fn format_digests(digests: &FileDigests) -> String {
    [
        format!("SHA-256: {}", digests.sha256),
        format!("MD5: {}", digests.md5),
        format!("SHA-1: {}", digests.sha1),
        format!("SHA-512: {}", digests.sha512),
        format!("BLAKE2b-256: {}", digests.blake2b256),
        format!("SM3: {}", digests.sm3),
    ]
    .join("\n")
}

fn copied_toast(label: &str, digest: &str) -> String {
    let preview: String = digest.chars().take(12).collect();
    if digest.chars().count() > 12 {
        format!("Copied {label}: {preview}…")
    } else {
        format!("Copied {label}: {digest}")
    }
}

fn parse_compute_action(action_id: &str) -> Option<Algo> {
    match action_id {
        "compute-sha256" => Some(Algo::Sha256),
        "compute-md5" => Some(Algo::Md5),
        "compute-sha1" => Some(Algo::Sha1),
        "compute-sha512" => Some(Algo::Sha512),
        "compute-blake2b256" => Some(Algo::Blake2b256),
        "compute-sm3" => Some(Algo::Sm3),
        "compute-all" => Some(Algo::All),
        _ => None,
    }
}

fn match_command(input: &str) -> Option<(Cmd, &str)> {
    let trimmed = input.trim();
    for (name, cmd) in COMMANDS {
        let mut chars = trimmed.chars();
        let mut matched = true;
        for expected in name.chars() {
            match chars.next() {
                Some(actual) if actual.eq_ignore_ascii_case(&expected) => {}
                _ => {
                    matched = false;
                    break;
                }
            }
        }
        if !matched {
            continue;
        }
        let rest = chars.as_str();
        if rest.is_empty() || rest.starts_with(|ch: char| ch.is_whitespace()) {
            return Some((*cmd, rest.trim()));
        }
    }
    None
}

fn split_expected(rest: &str) -> (String, Option<String>) {
    let rest = rest.trim();
    if let Some((front, last)) = rest.rsplit_once(char::is_whitespace)
        && is_checksum_hex(last.trim())
    {
        return (front.trim().to_owned(), Some(last.trim().to_owned()));
    }
    (rest.to_owned(), None)
}

enum PathKind {
    File(PathBuf),
    Missing(PathBuf),
    NotFile(PathBuf),
    NotPath,
}

fn classify_path(raw: &str) -> PathKind {
    let raw = raw.trim();
    if !looks_like_path(raw) {
        return PathKind::NotPath;
    }
    let path = expand_user(raw);
    if path.is_file() {
        PathKind::File(path)
    } else if path.exists() {
        PathKind::NotFile(path)
    } else {
        PathKind::Missing(path)
    }
}

fn looks_like_path(raw: &str) -> bool {
    raw.starts_with('/')
        || raw.starts_with('~')
        || raw.starts_with("./")
        || raw.starts_with("../")
        || raw.contains('/')
        || raw.contains('\\')
}

fn expand_user(raw: &str) -> PathBuf {
    let Some(rest) = raw.strip_prefix('~') else {
        return PathBuf::from(raw);
    };
    let Some(home) = dirs::home_dir() else {
        return PathBuf::from(raw);
    };
    if rest.is_empty() {
        return home;
    }
    if let Some(stripped) = rest.strip_prefix(['/', '\\']) {
        home.join(stripped)
    } else {
        PathBuf::from(raw)
    }
}

fn is_checksum_hex(value: &str) -> bool {
    matches!(value.len(), 32 | 40 | 64 | 128) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn looks_like_base64(input: &str) -> bool {
    let input = input.trim();
    if input.len() < 12 || is_plain_lowercase_word(input) {
        return false;
    }
    if !input
        .bytes()
        .all(|byte| byte.is_ascii_whitespace() || is_base64_char(byte))
    {
        return false;
    }
    if input.bytes().any(|byte| byte.is_ascii_whitespace()) {
        return false;
    }
    decode_base64(input).is_some_and(|decoded| printable_utf8(&decoded))
}

fn is_plain_lowercase_word(input: &str) -> bool {
    !input.is_empty() && input.bytes().all(|byte| byte.is_ascii_lowercase())
}

fn printable_utf8(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    !text.is_empty()
        && text
            .chars()
            .all(|ch| matches!(ch, '\n' | '\r' | '\t') || !ch.is_control())
}

fn preview_decoded(bytes: &[u8]) -> (String, String) {
    if let Ok(text) = std::str::from_utf8(bytes)
        && printable_utf8(bytes)
    {
        return (
            format!("UTF-8 · {}", util::truncate_chars(text, 80)),
            text.to_owned(),
        );
    }
    (binary_preview(bytes), hex_encode(bytes))
}

fn binary_preview(bytes: &[u8]) -> String {
    let end = bytes.len().min(8);
    let hex = hex_encode(&bytes[..end]);
    if bytes.len() > 8 {
        format!("{} bytes · {hex}…", bytes.len())
    } else {
        format!("{} bytes · {hex}", bytes.len())
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    if bytes >= GIB && bytes.is_multiple_of(GIB) {
        format!("{} GiB", bytes / GIB)
    } else if bytes >= MIB && bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else if bytes >= KIB && bytes.is_multiple_of(KIB) {
        format!("{} KiB", bytes / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn hex_encode(bytes: impl AsRef<[u8]>) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = bytes.as_ref();
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

const STANDARD_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn encode_base64(data: &[u8], url_safe: bool) -> String {
    let alphabet = if url_safe {
        URL_ALPHABET
    } else {
        STANDARD_ALPHABET
    };
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut index = 0;
    while index + 3 <= data.len() {
        let value =
            ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8) | data[index + 2] as u32;
        push_quantum(&mut out, alphabet, value, 4);
        index += 3;
    }
    match data.len() - index {
        1 => {
            let value = (data[index] as u32) << 16;
            push_quantum(&mut out, alphabet, value, 2);
            out.push('=');
            out.push('=');
        }
        2 => {
            let value = ((data[index] as u32) << 16) | ((data[index + 1] as u32) << 8);
            push_quantum(&mut out, alphabet, value, 3);
            out.push('=');
        }
        _ => {}
    }
    out
}

fn push_quantum(out: &mut String, alphabet: &[u8; 64], value: u32, chars: usize) {
    let shifts = [18, 12, 6, 0];
    for shift in shifts.into_iter().take(chars) {
        out.push(alphabet[((value >> shift) & 0x3f) as usize] as char);
    }
}

/// RFC 4648 standard or URL-safe Base64, padded or unpadded. ASCII whitespace is ignored.
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() {
        return None;
    }
    let pad_at = bytes.iter().position(|byte| *byte == b'=');
    let (data, padding) = if let Some(pos) = pad_at {
        if bytes[pos..].iter().any(|byte| *byte != b'=') {
            return None;
        }
        let padding = bytes.len() - pos;
        if padding > 2 || !(pos + padding).is_multiple_of(4) {
            return None;
        }
        (&bytes[..pos], padding)
    } else {
        (bytes.as_slice(), 0usize)
    };
    if data.is_empty() || data.len() % 4 == 1 {
        return None;
    }
    let url_safe = data.contains(&b'-') || data.contains(&b'_');
    let standard = data.contains(&b'+') || data.contains(&b'/');
    if url_safe && standard {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
    let (groups, rest) = data.as_chunks::<4>();
    for chunk in groups {
        let value = quantum(chunk, url_safe)?;
        out.extend_from_slice(&[(value >> 16) as u8, (value >> 8) as u8, value as u8]);
    }
    match (rest.len(), padding) {
        (0, 0) => {}
        (2, 0 | 2) => {
            let value = quantum(&[rest[0], rest[1], b'A', b'A'], url_safe)?;
            out.push((value >> 16) as u8);
        }
        (3, 0 | 1) => {
            let value = quantum(&[rest[0], rest[1], rest[2], b'A'], url_safe)?;
            out.push((value >> 16) as u8);
            out.push((value >> 8) as u8);
        }
        _ => return None,
    }
    Some(out)
}

fn quantum(chars: &[u8], url_safe: bool) -> Option<u32> {
    let a = base64_value(chars[0], url_safe)?;
    let b = base64_value(chars[1], url_safe)?;
    let c = base64_value(chars[2], url_safe)?;
    let d = base64_value(chars[3], url_safe)?;
    Some((a << 18) | (b << 12) | (c << 6) | d)
}

fn base64_value(byte: u8, url_safe: bool) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' if !url_safe => Some(62),
        b'/' if !url_safe => Some(63),
        b'-' if url_safe => Some(62),
        b'_' if url_safe => Some(63),
        _ => None,
    }
}

fn is_base64_char(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'-' | b'_' | b'=')
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use std::path::PathBuf;

    use spark_core::{ItemAction, QueryContext, SearchItem};
    use tokio_util::sync::CancellationToken;

    use super::{
        CancelCtx, FileDigests, FileHashPolicy, HashThresholdConfig, HashToolsPlugin, STREAM_CHUNK,
        decode_base64, digest_bytes, dwell_policy, encode_base64, hash_file_at, hash_reader,
        matches_global_query,
    };
    use crate::util::{self, BuiltinPlugin};

    const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const EMPTY_MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";
    const EMPTY_SHA1: &str = "da39a3ee5e6b4b0d3255bfef95601890afd80709";
    const EMPTY_SHA512: &str = "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e";
    const EMPTY_BLAKE2B256: &str =
        "0e5751c026e543b2e8ab2eb06099daa1d1e5df47778f7787faab45cdf12fe3a8";
    const EMPTY_SM3: &str = "1ab21d8355cfa17f8e61194831e81a8f22bec8c728fefb747ed035eb5082aa2b";

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    const ABC_MD5: &str = "900150983cd24fb0d6963f7d28e17f72";
    const ABC_SHA1: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    const ABC_SHA512: &str = "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f";
    const ABC_BLAKE2B256: &str = "bddd813c634239723171ef3fee98579b94964e3bb1cb3e427262c8c068d52319";
    const ABC_SM3: &str = "66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0";

    fn assert_vectors(digests: &FileDigests, empty: bool) {
        if empty {
            assert_eq!(digests.sha256, EMPTY_SHA256);
            assert_eq!(digests.md5, EMPTY_MD5);
            assert_eq!(digests.sha1, EMPTY_SHA1);
            assert_eq!(digests.sha512, EMPTY_SHA512);
            assert_eq!(digests.blake2b256, EMPTY_BLAKE2B256);
            assert_eq!(digests.sm3, EMPTY_SM3);
        } else {
            assert_eq!(digests.sha256, ABC_SHA256);
            assert_eq!(digests.md5, ABC_MD5);
            assert_eq!(digests.sha1, ABC_SHA1);
            assert_eq!(digests.sha512, ABC_SHA512);
            assert_eq!(digests.blake2b256, ABC_BLAKE2B256);
            assert_eq!(digests.sm3, ABC_SM3);
        }
    }

    struct ByteAtATime<'a> {
        data: &'a [u8],
        pos: usize,
    }

    impl Read for ByteAtATime<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.data.len() || buf.is_empty() {
                return Ok(0);
            }
            buf[0] = self.data[self.pos];
            self.pos += 1;
            Ok(1)
        }
    }

    struct CancelProbe {
        data: Vec<u8>,
        pos: usize,
        cancel_after: usize,
        token: CancellationToken,
        delivered: Arc<AtomicUsize>,
    }

    impl Read for CancelProbe {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.pos >= self.cancel_after {
                self.token.cancel();
                return Err(std::io::Error::other("read past cancellation point"));
            }
            if self.pos >= self.data.len() || buf.is_empty() {
                return Ok(0);
            }
            let n = (self.data.len() - self.pos)
                .min(buf.len())
                .min(self.cancel_after - self.pos);
            buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
            self.pos += n;
            self.delivered.store(self.pos, Ordering::SeqCst);
            if self.pos >= self.cancel_after {
                self.token.cancel();
            }
            Ok(n)
        }
    }

    fn hash_ctx(terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                "hash".to_owned()
            } else {
                format!("hash {terms}")
            },
            trigger: Some("hash".to_owned()),
            terms: terms.to_owned(),
            limit: 50,
        }
    }

    fn global_ctx(raw: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: raw.to_owned(),
            trigger: None,
            terms: raw.to_owned(),
            limit: 50,
        }
    }

    fn fast_config() -> HashThresholdConfig {
        HashThresholdConfig {
            small_dwell_ms: 0,
            medium_dwell_ms: 0,
            ..HashThresholdConfig::default()
        }
    }

    fn write_temp(name: &str, bytes: &[u8]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, bytes).unwrap();
        (dir, path)
    }

    fn copied(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::CopyText { text } => text.as_str(),
            other => panic!("expected copy, got {other:?}"),
        }
    }

    #[test]
    fn rfc_vectors_match_memory_and_multichunk_streams() {
        assert_vectors(&digest_bytes(b""), true);
        assert_vectors(&digest_bytes(b"abc"), false);

        let token = CancellationToken::new();
        let ctx = CancelCtx { cancel: &token };
        for (bytes, empty) in [(b"".as_slice(), true), (b"abc".as_slice(), false)] {
            let streamed = hash_reader(
                ByteAtATime {
                    data: bytes,
                    pos: 0,
                },
                &ctx,
                None,
            )
            .unwrap()
            .unwrap()
            .0;
            assert_vectors(&streamed, empty);
            let (_dir, path) = write_temp("vector.bin", bytes);
            let from_file = hash_file_at(&path, &ctx, None).unwrap().unwrap().0;
            assert_vectors(&from_file, empty);
        }

        let mut large = Vec::with_capacity(STREAM_CHUNK + 128);
        for index in 0..(STREAM_CHUNK + 128) {
            large.push((index % 251) as u8);
        }
        assert!(large.len() > STREAM_CHUNK);
        let memory = digest_bytes(&large);
        let (_dir, path) = write_temp("large.bin", &large);
        let streamed = hash_file_at(&path, &ctx, None).unwrap().unwrap().0;
        assert_eq!(streamed, memory);
        assert_ne!(streamed.sha256, streamed.md5);
        assert_eq!(streamed.sha256.len(), 64);
        assert_eq!(streamed.sha512.len(), 128);
    }

    #[test]
    fn threshold_policy_uses_three_tiers() {
        let cfg = HashThresholdConfig::default();
        assert_eq!(cfg.small_max_bytes, 16 * 1024 * 1024);
        assert_eq!(cfg.small_dwell_ms, 200);
        assert_eq!(cfg.medium_max_bytes, 256 * 1024 * 1024);
        assert_eq!(cfg.medium_dwell_ms, 1000);
        assert_eq!(cfg.base64_max_bytes, 256 * 1024);
        assert_eq!(
            dwell_policy(0, &cfg),
            FileHashPolicy::AutoAfterDwell(Duration::from_millis(200))
        );
        assert_eq!(
            dwell_policy(16 * 1024 * 1024, &cfg),
            FileHashPolicy::AutoAfterDwell(Duration::from_millis(200))
        );
        assert_eq!(
            dwell_policy(16 * 1024 * 1024 + 1, &cfg),
            FileHashPolicy::AutoAfterDwell(Duration::from_millis(1000))
        );
        assert_eq!(
            dwell_policy(256 * 1024 * 1024, &cfg),
            FileHashPolicy::AutoAfterDwell(Duration::from_millis(1000))
        );
        assert_eq!(
            dwell_policy(256 * 1024 * 1024 + 1, &cfg),
            FileHashPolicy::ExplicitOnly
        );
    }

    #[tokio::test]
    async fn cancellation_during_dwell_returns_empty_without_hashing() {
        let plugin = HashToolsPlugin::with_config(HashThresholdConfig {
            small_dwell_ms: 5_000,
            medium_dwell_ms: 5_000,
            ..HashThresholdConfig::default()
        });
        let (_dir, path) = write_temp("dwell.bin", b"abc");
        plugin.set_selected_files(vec![path]);
        let cancel = CancellationToken::new();
        let killer = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            killer.cancel();
        });
        let started = tokio::time::Instant::now();
        let items = plugin.run_query(&hash_ctx(""), &cancel).await;
        assert!(items.is_empty());
        assert!(started.elapsed() < Duration::from_millis(1_500));
        assert!(util::lock(&plugin.cache).is_empty());
    }

    #[test]
    fn cancellation_mid_stream_stops_before_the_rest_of_the_file() {
        let token = CancellationToken::new();
        let delivered = Arc::new(AtomicUsize::new(0));
        let data = vec![7u8; STREAM_CHUNK + 128];
        let reader = CancelProbe {
            data: data.clone(),
            pos: 0,
            cancel_after: STREAM_CHUNK,
            token: token.clone(),
            delivered: Arc::clone(&delivered),
        };
        let ctx = CancelCtx { cancel: &token };
        let hashed = hash_reader(reader, &ctx, None).unwrap();
        assert!(hashed.is_none());
        let seen = delivered.load(Ordering::SeqCst);
        assert!(seen > 0 && seen < data.len(), "delivered {seen}");
        assert!(token.is_cancelled());
    }

    #[tokio::test]
    async fn cache_hit_is_immediate_and_invalidates_when_file_changes() {
        let plugin = HashToolsPlugin::with_config(HashThresholdConfig {
            small_dwell_ms: 30_000,
            medium_dwell_ms: 30_000,
            ..HashThresholdConfig::default()
        });
        let (_dir, path) = write_temp("cached.bin", b"abc");
        plugin.set_selected_files(vec![path.clone()]);
        let outcome = plugin
            .run_execute(
                "compute-sha256",
                &path.display().to_string(),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(outcome.copy_text.as_deref(), Some(ABC_SHA256));
        let started = tokio::time::Instant::now();
        let items = plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "cache hit dwelt"
        );
        assert!(items.iter().any(|item| item.subtitle == ABC_SHA256));
        assert!(items.iter().all(|item| !item.title.starts_with("Compute ")));

        let fresh_plugin = HashToolsPlugin::with_config(fast_config());
        let (_other, changing) = write_temp("change.bin", b"abc");
        fresh_plugin.set_selected_files(vec![changing.clone()]);
        let first = fresh_plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        assert!(first.iter().any(|item| item.subtitle == ABC_SHA256));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&changing, b"abcd-changed").unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(&changing)
            .unwrap();
        file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
            .unwrap();
        drop(file);
        let again = fresh_plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        assert!(again.iter().all(|item| item.subtitle != ABC_SHA256));
        let fresh = digest_bytes(b"abcd-changed");
        assert!(again.iter().any(|item| item.subtitle == fresh.sha256));
        assert_ne!(fresh.sha256, ABC_SHA256);
    }

    #[tokio::test]
    async fn explicit_only_computes_on_enter_then_caches_the_digest() {
        let plugin = HashToolsPlugin::with_config(HashThresholdConfig {
            small_max_bytes: 1,
            small_dwell_ms: 30_000,
            medium_max_bytes: 8,
            medium_dwell_ms: 30_000,
            base64_max_bytes: 256 * 1024,
        });
        let data = vec![b'q'; 64];
        let (_dir, path) = write_temp("payload.bin", &data);
        plugin.set_selected_files(vec![path.clone()]);
        let started = tokio::time::Instant::now();
        let items = plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        assert!(started.elapsed() < Duration::from_millis(500));
        let compute = items
            .iter()
            .find(|item| item.title.starts_with("Compute SHA-256 · payload.bin ("))
            .expect("sha256 compute row");
        assert!(compute.title.contains("(64 B)"));
        assert_eq!(items.len(), 7);
        let (action_id, payload) = match &compute.primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "hash-tools");
                (action_id.clone(), payload.clone())
            }
            other => panic!("expected execute, got {other:?}"),
        };
        let outcome = plugin
            .run_execute(&action_id, &payload, &CancellationToken::new())
            .await
            .unwrap();
        let expected = digest_bytes(&data);
        assert_eq!(outcome.copy_text.as_deref(), Some(expected.sha256.as_str()));
        assert_eq!(
            outcome.toast.as_deref(),
            Some(format!("Copied SHA-256: {}…", &expected.sha256[..12]).as_str())
        );
        let cached = plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        assert!(cached.iter().any(|item| item.subtitle == expected.sha256));
        assert!(cached.iter().any(|item| item.subtitle == expected.md5));
        assert!(
            cached
                .iter()
                .all(|item| !item.title.starts_with("Compute "))
        );
        assert_eq!(util::lock(&plugin.cache).len(), 1);
    }

    #[test]
    fn base64_roundtrip_standard_url_and_rejects_invalid() {
        let chinese = "你好，世界";
        let standard = encode_base64(chinese.as_bytes(), false);
        let url = encode_base64(chinese.as_bytes(), true);
        assert_eq!(decode_base64(&standard).unwrap(), chinese.as_bytes());
        assert_eq!(decode_base64(&url).unwrap(), chinese.as_bytes());
        assert_eq!(decode_base64("aGVs\nbG8=").unwrap(), b"hello");
        assert_eq!(decode_base64("aGVsbG8").unwrap(), b"hello");
        let raw = [0xfb, 0xef, 0xff];
        let std_raw = encode_base64(&raw, false);
        let url_raw = encode_base64(&raw, true);
        assert_eq!(std_raw, "++//");
        assert_eq!(url_raw, "--__");
        assert_eq!(decode_base64(&std_raw).unwrap(), raw);
        assert_eq!(decode_base64(&url_raw).unwrap(), raw);
        assert!(decode_base64("@@@").is_none());
        assert!(decode_base64("a===").is_none());
        assert!(decode_base64("====").is_none());
        assert!(decode_base64("abcde").is_none());
        assert!(decode_base64("++__").is_none());
        assert!(decode_base64("aGVs=bG8").is_none());
        assert!(decode_base64("   ").is_none());
    }

    #[tokio::test]
    async fn checksum_verification_matches_and_mismatches() {
        let plugin = HashToolsPlugin::with_config(fast_config());
        let (_dir, path) = write_temp("check.bin", b"abc");
        plugin.set_selected_files(vec![path.clone()]);
        let digests = digest_bytes(b"abc");
        let matched = plugin
            .run_query(
                &hash_ctx(&digests.md5.to_ascii_uppercase()),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(matched[0].title, "✓ Checksum Verified (MD5)");
        let missed = plugin
            .run_query(&hash_ctx(&"ab".repeat(16)), &CancellationToken::new())
            .await;
        assert_eq!(missed[0].title, "✗ Checksum Mismatch (MD5)");
        let via_path = format!("{} {}", path.display(), digests.sha256);
        let path_hit = plugin
            .run_query(&hash_ctx(&via_path), &CancellationToken::new())
            .await;
        assert_eq!(path_hit[0].title, "✓ Checksum Verified (SHA-256)");
        let sm3_only = plugin
            .run_query(&global_ctx(&digests.sm3), &CancellationToken::new())
            .await;
        assert_eq!(sm3_only[0].title, "✓ Checksum Verified (SM3)");
        let neither = plugin
            .run_query(&global_ctx(&"cd".repeat(32)), &CancellationToken::new())
            .await;
        assert_eq!(neither[0].title, "✗ Checksum Mismatch (SHA-256)");
    }

    #[tokio::test]
    async fn text_and_base64_queries_order_decode_encode_and_hashes() {
        let plugin = HashToolsPlugin::new();
        let meta = plugin.meta();
        assert_eq!(meta.id, "hash-tools");
        assert_eq!(meta.name, "Hash & Base64");
        assert_eq!(meta.trigger, "hash");
        assert_eq!(meta.icon_key, "hash");
        assert_eq!(meta.accent_hex, "#8B5CF6");
        assert_eq!(meta.debounce_ms, 0);

        let hello = plugin
            .run_query(&hash_ctx("hello"), &CancellationToken::new())
            .await;
        let digests = digest_bytes(b"hello");
        assert_eq!(hello[0].title, "SHA-256");
        assert_eq!(hello[0].subtitle, digests.sha256);
        assert!(
            hello
                .iter()
                .any(|item| item.title == "SM3" && item.subtitle == digests.sm3)
        );
        assert!(hello.iter().any(|item| item.title == "Base64 Encode"));
        assert!(
            hello
                .iter()
                .any(|item| item.title == "Base64 URL-Safe Encode")
        );
        assert_eq!(
            copied(
                hello
                    .iter()
                    .find(|item| item.title == "Base64 Encode")
                    .unwrap()
            ),
            encode_base64(b"hello", false)
        );

        let md5_first = plugin
            .run_query(&global_ctx("md5 hello"), &CancellationToken::new())
            .await;
        assert_eq!(md5_first[0].title, "MD5");
        assert_eq!(md5_first[0].subtitle, digests.md5);

        let decoded = plugin
            .run_query(&hash_ctx("aGVsbG8="), &CancellationToken::new())
            .await;
        assert_eq!(decoded[0].title, "Base64 Decode");
        assert!(decoded[0].subtitle.contains("hello"));
        assert_eq!(copied(&decoded[0]), "hello");
        assert_eq!(decoded[1].title, "Base64 Encode");

        let chinese = plugin
            .run_query(&global_ctx("b64 你好，世界"), &CancellationToken::new())
            .await;
        assert_eq!(chinese[0].title, "Base64 Encode");
        assert_eq!(
            copied(&chinese[0]),
            encode_base64("你好，世界".as_bytes(), false)
        );
        assert_eq!(chinese[1].title, "Base64 URL-Safe Encode");

        let pasted = "aGVsbG8gd29ybGQ=";
        assert!(matches_global_query(pasted));
        assert!(matches_global_query("sha256 hello"));
        assert!(matches_global_query("blake2 hello"));
        assert!(matches_global_query(&"ab".repeat(16)));
        assert!(!matches_global_query("aaaaaaaaaaaa"));
        assert!(!matches_global_query("hello"));
        let auto = plugin
            .run_query(&global_ctx(pasted), &CancellationToken::new())
            .await;
        assert_eq!(auto[0].title, "Base64 Decode");
        assert_eq!(copied(&auto[0]), "hello world");
    }

    #[tokio::test]
    async fn small_file_includes_base64_encode_and_decode() {
        let plugin = HashToolsPlugin::with_config(fast_config());
        let (_dir, path) = write_temp("encoded.txt", b"aGVsbG8=");
        plugin.set_selected_files(vec![path]);
        let items = plugin
            .run_query(&hash_ctx(""), &CancellationToken::new())
            .await;
        let encode = items
            .iter()
            .find(|item| item.title == "Base64 Encode File")
            .unwrap();
        assert_eq!(copied(encode), encode_base64(b"aGVsbG8=", false));
        let decode = items
            .iter()
            .find(|item| item.title == "Base64 Decode File")
            .unwrap();
        assert!(decode.subtitle.contains("hello"));
        assert_eq!(copied(decode), "hello");
    }

    #[tokio::test]
    async fn execute_all_copies_every_digest() {
        let plugin = HashToolsPlugin::new();
        let (_dir, path) = write_temp("all.bin", b"abc");
        let outcome = plugin
            .run_execute(
                "compute-all",
                &path.display().to_string(),
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        let text = outcome.copy_text.unwrap();
        assert!(text.contains(&format!("SHA-256: {ABC_SHA256}")));
        assert!(text.contains(&format!("MD5: {ABC_MD5}")));
        assert!(text.contains(&format!("SHA-1: {ABC_SHA1}")));
        assert!(text.contains(&format!("SHA-512: {ABC_SHA512}")));
        assert!(text.contains(&format!("BLAKE2b-256: {ABC_BLAKE2B256}")));
        assert!(text.contains(&format!("SM3: {ABC_SM3}")));
        assert_eq!(
            outcome.toast.as_deref(),
            Some(format!("Copied all hashes: {}…", &ABC_SHA256[..12]).as_str())
        );
    }
}
