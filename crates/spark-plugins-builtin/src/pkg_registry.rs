//! Crates.io and npm registry lookup, plus in-place manifest updates.
//!
//! `crate <query>` / `npm <query>` search the public registries. An empty query
//! inspects the active `Cargo.toml` or `package.json` and can rewrite outdated
//! version requirements without disturbing comments, feature lists, or prefixes.

#![cfg_attr(not(test), allow(dead_code))]

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::util::{self, BuiltinPlugin, ItemDraft};

const USER_AGENT: &str = "spark-launcher/0.1.0 (https://github.com/draki-apps/spark)";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
const CACHE_TTL: Duration = Duration::from_secs(60);
const SEARCH_PAGE: usize = 8;
const MAX_INSPECT_DEPS: usize = 24;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CACHE_ENTRIES: usize = 128;
const LOOKUP_CONCURRENCY: usize = 6;
const CRATES_ORIGIN: &str = "https://crates.io";
const NPM_ORIGIN: &str = "https://registry.npmjs.org";

pub(crate) const CRATE_META: util::PluginMeta = util::PluginMeta {
    id: "crate-registry",
    name: "Crates.io",
    description: "Search crates.io and update Cargo.toml dependencies",
    trigger: "crate",
    icon_key: "code",
    accent_hex: "#DEA584",
    category: "Developer",
    placeholder: "Search crates.io (or empty to check Cargo.toml updates)",
    debounce_ms: 200,
};

pub(crate) const NPM_META: util::PluginMeta = util::PluginMeta {
    id: "npm-registry",
    name: "npm Registry",
    description: "Search the npm registry and update package.json dependencies",
    trigger: "npm",
    icon_key: "code",
    accent_hex: "#CB3837",
    category: "Developer",
    placeholder: "Search npm packages (or empty to check package.json updates)",
    debounce_ms: 200,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeclaredDep {
    pub name: String,
    pub version_req: String,
    pub section: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RegistryKind {
    Crates,
    Npm,
}

struct Endpoint {
    client: reqwest::Client,
    cache: Arc<Mutex<HashMap<String, (Instant, String)>>>,
    base_url: String,
}

struct ManifestDep {
    name: String,
    section: String,
    version_req: String,
    inner: Range<usize>,
}

struct CheckedDep {
    index: usize,
    dep: DeclaredDep,
    latest: Option<String>,
}

#[derive(Debug)]
enum FetchFail {
    Cancelled,
    Network,
}

enum Header {
    NotHeader,
    Section(Option<&'static str>),
}

enum JsonFrame {
    Object { key: Option<String> },
    Array,
}

struct SemVer {
    parts: Vec<u64>,
    pre: Vec<PreSeg>,
}

enum PreSeg {
    Num(u64),
    Text(String),
}

#[derive(serde::Deserialize)]
struct UpdateRequest {
    manifest: String,
    updates: Vec<UpdatePair>,
}

#[derive(serde::Deserialize)]
struct UpdatePair {
    name: String,
    version: String,
}

struct CrateHit {
    name: String,
    version: String,
    description: String,
    downloads: u64,
    homepage: String,
    repository: String,
    documentation: String,
}

struct NpmHit {
    name: String,
    version: String,
    description: String,
    repository: String,
}

#[derive(Clone, Copy)]
struct SrcLine<'a> {
    abs: usize,
    text: &'a str,
}

pub struct CrateRegistryPlugin {
    active_context: Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
    endpoint: Endpoint,
}

pub struct NpmRegistryPlugin {
    active_context: Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
    endpoint: Endpoint,
}

macro_rules! registry_plugin {
    ($type:ident, $meta:ident, $kind:expr, $origin:expr) => {
        impl $type {
            pub fn new() -> Self {
                Self::with_base($origin, REQUEST_TIMEOUT)
            }

            pub fn set_active_context(
                &self,
                active_dir: Option<PathBuf>,
                selected_files: Vec<PathBuf>,
            ) {
                *util::lock(&self.active_context) = (active_dir, selected_files);
            }

            pub(crate) fn with_base(base_url: impl Into<String>, timeout: Duration) -> Self {
                let base_url = base_url.into();
                Self {
                    active_context: Mutex::new((None, Vec::new())),
                    endpoint: Endpoint::new(base_url, timeout),
                }
            }

            async fn run_query(
                &self,
                ctx: &QueryContext,
                cancel: &CancellationToken,
            ) -> Vec<SearchItem> {
                run_query($kind, &self.active_context, &self.endpoint, ctx, cancel).await
            }

            async fn run_execute(
                &self,
                action_id: &str,
                payload: &str,
                cancel: &CancellationToken,
            ) -> anyhow::Result<PluginActionOutcome> {
                run_execute($kind, &self.endpoint, action_id, payload, cancel).await
            }
        }

        impl BuiltinPlugin for $type {
            fn meta(&self) -> &'static util::PluginMeta {
                &$meta
            }

            fn query<'a>(
                &'a self,
                ctx: &'a QueryContext,
                cancel: &'a CancellationToken,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>>
            {
                util::box_future(self.run_query(ctx, cancel))
            }

            fn execute<'a>(
                &'a self,
                action_id: &'a str,
                payload: &'a str,
                cancel: &'a CancellationToken,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>>
                        + Send
                        + 'a,
                >,
            > {
                util::box_future(self.run_execute(action_id, payload, cancel))
            }
        }
    };
}

registry_plugin!(
    CrateRegistryPlugin,
    CRATE_META,
    RegistryKind::Crates,
    CRATES_ORIGIN
);
registry_plugin!(NpmRegistryPlugin, NPM_META, RegistryKind::Npm, NPM_ORIGIN);

impl Endpoint {
    fn new(base_url: String, timeout: Duration) -> Self {
        Self {
            client: build_client(timeout, &base_url),
            cache: Arc::new(Mutex::new(HashMap::new())),
            base_url,
        }
    }

    fn invalidate(&self) {
        util::lock(&self.cache).clear();
    }
}

fn build_client(timeout: Duration, base_url: &str) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(timeout)
        .connect_timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(4))
        .retry(reqwest::retry::never());
    if is_loopback_base(base_url) {
        builder = builder.no_proxy();
    }
    builder.build().unwrap_or_else(|_| {
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(timeout)
            .no_proxy()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

fn is_loopback_base(base_url: &str) -> bool {
    Url::parse(base_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .is_some_and(|host| host == "127.0.0.1" || host == "localhost" || host == "::1")
}

async fn run_query(
    kind: RegistryKind,
    active_context: &Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
    endpoint: &Endpoint,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let query = util::search_text(ctx).trim();
    let items = if query.is_empty() {
        inspect_manifest(kind, active_context, endpoint, cancel).await
    } else {
        search_registry(kind, endpoint, query, cancel).await
    };
    apply_limit(items, ctx.limit)
}

async fn run_execute(
    kind: RegistryKind,
    endpoint: &Endpoint,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    if cancel.is_cancelled() {
        anyhow::bail!("cancelled");
    }
    if action_id != "update-dep" && action_id != "update-all" {
        anyhow::bail!("unsupported registry action `{action_id}`");
    }
    let request: UpdateRequest = serde_json::from_str(payload)
        .map_err(|err| anyhow::anyhow!("invalid dependency update payload: {err}"))?;
    let path = PathBuf::from(&request.manifest);
    let manifest = manifest_file_name(kind);
    if path.file_name().and_then(|name| name.to_str()) != Some(manifest) {
        anyhow::bail!("refusing to update {}", path.display());
    }
    let original = std::fs::read_to_string(&path)
        .map_err(|err| anyhow::anyhow!("failed to read {}: {err}", path.display()))?;
    let pairs: Vec<(String, String)> = request
        .updates
        .into_iter()
        .filter(|pair| !pair.name.trim().is_empty() && !pair.version.trim().is_empty())
        .map(|pair| (pair.name, pair.version))
        .collect();
    let (updated, count) = match kind {
        RegistryKind::Crates => update_cargo_toml_versions(&original, &pairs),
        RegistryKind::Npm => update_package_json_versions(&original, &pairs),
    };
    if updated != original {
        util::write_atomic(&path, updated.as_bytes())?;
    }
    endpoint.invalidate();
    let toast = if count == 0 {
        format!("No dependency versions changed in {manifest}")
    } else if pairs.len() == 1 {
        format!("Updated {} → {} in {manifest}", pairs[0].0, pairs[0].1)
    } else {
        format!("Updated {count} dependencies in {manifest}")
    };
    Ok(util::outcome(toast, false))
}

async fn search_registry(
    kind: RegistryKind,
    endpoint: &Endpoint,
    query: &str,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let url = search_url(kind, &endpoint.base_url, query);
    match cached_get(&endpoint.client, &endpoint.cache, &url, cancel).await {
        Err(FetchFail::Cancelled) => Vec::new(),
        Err(FetchFail::Network) => vec![offline_search_item(kind, query)],
        Ok(body) => match parse_search(kind, &body) {
            Ok(items) if items.is_empty() => vec![empty_search_item(kind, query)],
            Ok(items) => items,
            Err(()) => vec![offline_search_item(kind, query)],
        },
    }
}

async fn inspect_manifest(
    kind: RegistryKind,
    active_context: &Mutex<(Option<PathBuf>, Vec<PathBuf>)>,
    endpoint: &Endpoint,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let (active_dir, selected) = util::lock(active_context).clone();
    let file_name = manifest_file_name(kind);
    let Some(path) = resolve_manifest_path(file_name, active_dir.as_deref(), &selected) else {
        return vec![missing_manifest_item(kind)];
    };
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(_) => return vec![unreadable_manifest_item(kind, &path)],
    };
    let deps = cap_declared_deps(parse_manifest(kind, &content));
    if deps.is_empty() {
        return vec![no_deps_item(kind, &path)];
    }
    let checked = lookup_latest_versions(kind, endpoint, deps, cancel).await;
    if cancel.is_cancelled() {
        return Vec::new();
    }
    manifest_items(kind, &path, &checked)
}

async fn lookup_latest_versions(
    kind: RegistryKind,
    endpoint: &Endpoint,
    deps: Vec<DeclaredDep>,
    cancel: &CancellationToken,
) -> Vec<CheckedDep> {
    let mut pending = cap_declared_deps(deps).into_iter().enumerate();
    let mut inflight = JoinSet::new();
    let mut checked = Vec::new();
    while inflight.len() < LOOKUP_CONCURRENCY {
        let Some((index, dep)) = pending.next() else {
            break;
        };
        spawn_lookup(&mut inflight, kind, endpoint, cancel, index, dep);
    }
    while !inflight.is_empty() {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                inflight.abort_all();
                break;
            }
            joined = inflight.join_next() => {
                match joined {
                    Some(Ok(item)) => checked.push(item),
                    Some(Err(_)) => {}
                    None => break,
                }
                if cancel.is_cancelled() {
                    inflight.abort_all();
                    break;
                }
                if let Some((index, dep)) = pending.next() {
                    spawn_lookup(&mut inflight, kind, endpoint, cancel, index, dep);
                }
            }
        }
    }
    checked.sort_by_key(|item| item.index);
    checked
}

fn spawn_lookup(
    inflight: &mut JoinSet<CheckedDep>,
    kind: RegistryKind,
    endpoint: &Endpoint,
    cancel: &CancellationToken,
    index: usize,
    dep: DeclaredDep,
) {
    let client = endpoint.client.clone();
    let cache = Arc::clone(&endpoint.cache);
    let base = endpoint.base_url.clone();
    let cancel = cancel.clone();
    inflight.spawn(async move {
        let latest = fetch_latest(kind, &client, &cache, &base, &dep.name, &cancel).await;
        CheckedDep { index, dep, latest }
    });
}

async fn fetch_latest(
    kind: RegistryKind,
    client: &reqwest::Client,
    cache: &Mutex<HashMap<String, (Instant, String)>>,
    base: &str,
    name: &str,
    cancel: &CancellationToken,
) -> Option<String> {
    if cancel.is_cancelled() || name.is_empty() {
        return None;
    }
    let url = latest_url(kind, base, name);
    let body = cached_get(client, cache, &url, cancel).await.ok()?;
    parse_latest_version(kind, &body)
}

async fn cached_get(
    client: &reqwest::Client,
    cache: &Mutex<HashMap<String, (Instant, String)>>,
    url: &str,
    cancel: &CancellationToken,
) -> Result<String, FetchFail> {
    if let Some(hit) = cache_get(cache, url) {
        return Ok(hit);
    }
    let body = fetch_text(client, url, cancel).await?;
    cache_put(cache, url, &body);
    Ok(body)
}

fn cache_get(cache: &Mutex<HashMap<String, (Instant, String)>>, url: &str) -> Option<String> {
    let mut guard = util::lock(cache);
    let (stored, body) = guard.get(url)?;
    if cache_fresh(*stored, Instant::now(), CACHE_TTL) {
        return Some(body.clone());
    }
    guard.remove(url);
    None
}

fn cache_put(cache: &Mutex<HashMap<String, (Instant, String)>>, url: &str, body: &str) {
    let mut guard = util::lock(cache);
    if !guard.contains_key(url) {
        while guard.len() >= MAX_CACHE_ENTRIES {
            let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, (stored, _))| *stored)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            guard.remove(&oldest);
        }
    }
    guard.insert(url.to_owned(), (Instant::now(), body.to_owned()));
}

pub(crate) fn cache_fresh(stored: Instant, now: Instant, ttl: Duration) -> bool {
    now.checked_duration_since(stored)
        .is_some_and(|elapsed| elapsed < ttl)
}

async fn fetch_text(
    client: &reqwest::Client,
    url: &str,
    cancel: &CancellationToken,
) -> Result<String, FetchFail> {
    if cancel.is_cancelled() {
        return Err(FetchFail::Cancelled);
    }
    let pending = client.get(url).send();
    tokio::pin!(pending);
    let response = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(FetchFail::Cancelled),
        result = &mut pending => result.map_err(|_| FetchFail::Network)?,
    };
    let mut response = response
        .error_for_status()
        .map_err(|_| FetchFail::Network)?;
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BYTES as u64)
    {
        return Err(FetchFail::Network);
    }
    let mut body = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err(FetchFail::Cancelled);
        }
        let pending = response.chunk();
        tokio::pin!(pending);
        let chunk = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(FetchFail::Cancelled),
            result = &mut pending => result.map_err(|_| FetchFail::Network)?,
        };
        let Some(chunk) = chunk else {
            break;
        };
        if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
            return Err(FetchFail::Network);
        }
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| FetchFail::Network)
}

fn search_url(kind: RegistryKind, base: &str, query: &str) -> String {
    let base = base.trim_end_matches('/');
    let query = encode_form(query);
    match kind {
        RegistryKind::Crates => {
            format!("{base}/api/v1/crates?q={query}&per_page={SEARCH_PAGE}")
        }
        RegistryKind::Npm => format!("{base}/-/v1/search?text={query}&size={SEARCH_PAGE}"),
    }
}

fn latest_url(kind: RegistryKind, base: &str, name: &str) -> String {
    let base = base.trim_end_matches('/');
    let name = encode_path_segment(name);
    match kind {
        RegistryKind::Crates => format!("{base}/api/v1/crates/{name}"),
        RegistryKind::Npm => format!("{base}/{name}/latest"),
    }
}

fn browser_search_url(kind: RegistryKind, query: &str) -> String {
    let query = encode_form(query);
    match kind {
        RegistryKind::Crates => format!("https://crates.io/search?q={query}"),
        RegistryKind::Npm => format!("https://www.npmjs.com/search?q={query}"),
    }
}

fn encode_form(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

fn parse_search(kind: RegistryKind, body: &str) -> Result<Vec<SearchItem>, ()> {
    match kind {
        RegistryKind::Crates => {
            let hits = parse_crate_search(body)?;
            Ok(hits
                .into_iter()
                .take(SEARCH_PAGE)
                .enumerate()
                .map(|(index, hit)| crate_search_item(&hit, index))
                .collect())
        }
        RegistryKind::Npm => {
            let hits = parse_npm_search(body)?;
            Ok(hits
                .into_iter()
                .take(SEARCH_PAGE)
                .enumerate()
                .map(|(index, hit)| npm_search_item(&hit, index))
                .collect())
        }
    }
}

fn parse_crate_search(body: &str) -> Result<Vec<CrateHit>, ()> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|_| ())?;
    let crates = value
        .get("crates")
        .and_then(|item| item.as_array())
        .ok_or(())?;
    let mut hits = Vec::new();
    for crate_value in crates {
        let Some(name) = crate_value.get("name").and_then(|item| item.as_str()) else {
            continue;
        };
        let Some(version) = pick_crate_version(crate_value) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        hits.push(CrateHit {
            name: name.to_owned(),
            version,
            description: json_string(crate_value, "description"),
            downloads: json_u64(
                crate_value
                    .get("downloads")
                    .unwrap_or(&serde_json::Value::Null),
            ),
            homepage: json_string(crate_value, "homepage"),
            repository: json_string(crate_value, "repository"),
            documentation: json_string(crate_value, "documentation"),
        });
    }
    Ok(hits)
}

fn parse_npm_search(body: &str) -> Result<Vec<NpmHit>, ()> {
    let value: serde_json::Value = serde_json::from_str(body).map_err(|_| ())?;
    let objects = value
        .get("objects")
        .and_then(|item| item.as_array())
        .ok_or(())?;
    let mut hits = Vec::new();
    for object in objects {
        let Some(package) = object.get("package") else {
            continue;
        };
        let Some(name) = package.get("name").and_then(|item| item.as_str()) else {
            continue;
        };
        let Some(version) = package
            .get("version")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|version| !version.is_empty())
        else {
            continue;
        };
        hits.push(NpmHit {
            name: name.to_owned(),
            version: version.to_owned(),
            description: json_string(package, "description"),
            repository: npm_repository(package),
        });
    }
    Ok(hits)
}

fn parse_latest_version(kind: RegistryKind, body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    match kind {
        RegistryKind::Crates => pick_crate_version(&value),
        RegistryKind::Npm => value
            .get("version")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_owned),
    }
}

fn pick_crate_version(value: &serde_json::Value) -> Option<String> {
    let root = value.get("crate").unwrap_or(value);
    for key in ["max_stable_version", "max_version", "newest_version"] {
        if let Some(version) = root
            .get(key)
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|version| !version.is_empty())
        {
            return Some(version.to_owned());
        }
    }
    None
}

fn json_string(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn json_u64(value: &serde_json::Value) -> u64 {
    value
        .as_u64()
        .or_else(|| value.as_f64().map(|number| number.max(0.0) as u64))
        .unwrap_or(0)
}

fn npm_repository(package: &serde_json::Value) -> String {
    let repo = package
        .get("links")
        .and_then(|links| links.get("repository"));
    repo.and_then(|value| value.as_str())
        .or_else(|| {
            repo.and_then(|value| value.get("url"))
                .and_then(|value| value.as_str())
        })
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn crate_search_item(hit: &CrateHit, index: usize) -> SearchItem {
    let docs = crate_docs_url(&hit.name, &hit.version, &hit.documentation);
    let page = crates_page(&hit.name);
    let snippet = format!("{} = \"{}\"", hit.name, hit.version);
    let cargo_add = cargo_add_command(&hit.name, &hit.version);
    let mut secondary = vec![
        util::named(
            "copy-cargo-add",
            "Copy cargo add",
            "⇧⌘C",
            ItemAction::CopyText {
                text: cargo_add.clone(),
            },
        ),
        util::named(
            "open-docs",
            "Open docs.rs",
            "⌘D",
            ItemAction::OpenUrl { url: docs },
        ),
        util::named(
            "open-crates",
            "Open crates.io",
            "⌘O",
            ItemAction::OpenUrl { url: page },
        ),
    ];
    if let Some(repo) = clean_repository(&hit.repository) {
        secondary.push(util::named(
            "open-repo",
            "Open Repository",
            "⌥⌘O",
            ItemAction::OpenUrl { url: repo },
        ));
    }
    util::draft_item(ItemDraft {
        id: format!("crate-registry:{index}:{}", hit.name),
        title: format!("{}  v{}", hit.name, hit.version),
        subtitle: crate_subtitle(&hit.description, hit.downloads),
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: None,
        preview_text: Some(crate_preview(hit)),
        badge: Some(format!("v{}", hit.version)),
        score: 8_000 - index as i64,
        primary: ItemAction::CopyText { text: snippet },
        secondary,
    })
}

fn npm_search_item(hit: &NpmHit, index: usize) -> SearchItem {
    let snippet = format!("\"{}\": \"^{}\"", hit.name, hit.version);
    let pnpm_add = pnpm_add_command(&hit.name, &hit.version);
    let mut secondary = vec![
        util::named(
            "copy-pnpm-add",
            "Copy pnpm add",
            "⇧⌘C",
            ItemAction::CopyText { text: pnpm_add },
        ),
        util::named(
            "open-npm",
            "Open npmjs.com",
            "⌘O",
            ItemAction::OpenUrl {
                url: npm_page(&hit.name),
            },
        ),
    ];
    if let Some(repo) = clean_repository(&hit.repository) {
        secondary.push(util::named(
            "open-repo",
            "Open Repository",
            "⌥⌘O",
            ItemAction::OpenUrl { url: repo },
        ));
    }
    util::draft_item(ItemDraft {
        id: format!("npm-registry:{index}:{}", hit.name),
        title: format!("{}  v{}", hit.name, hit.version),
        subtitle: one_line(&hit.description),
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: None,
        preview_text: Some(npm_preview(hit)),
        badge: Some(format!("v{}", hit.version)),
        score: 8_000 - index as i64,
        primary: ItemAction::CopyText { text: snippet },
        secondary,
    })
}

fn crate_preview(hit: &CrateHit) -> String {
    let docs = crate_docs_url(&hit.name, &hit.version, &hit.documentation);
    let mut lines = Vec::new();
    if !hit.description.is_empty() {
        lines.push(hit.description.clone());
        lines.push(String::new());
    }
    lines.push(format!("**Latest:** v{}", hit.version));
    lines.push(format!(
        "**Downloads:** {}",
        format_downloads(hit.downloads)
    ));
    if !hit.homepage.is_empty() {
        lines.push(format!("**Homepage:** {}", hit.homepage));
    }
    if let Some(repo) = clean_repository(&hit.repository) {
        lines.push(format!("**Repository:** {repo}"));
    }
    lines.push(format!("**Docs:** {docs}"));
    lines.push(String::new());
    lines.push("```toml".to_owned());
    lines.push(format!("{} = \"{}\"", hit.name, hit.version));
    lines.push("```".to_owned());
    lines.push(String::new());
    lines.push(format!("`{}`", cargo_add_command(&hit.name, &hit.version)));
    lines.join("\n")
}

fn npm_preview(hit: &NpmHit) -> String {
    let mut lines = Vec::new();
    if !hit.description.is_empty() {
        lines.push(hit.description.clone());
        lines.push(String::new());
    }
    lines.push(format!("**Latest:** v{}", hit.version));
    if let Some(repo) = clean_repository(&hit.repository) {
        lines.push(format!("**Repository:** {repo}"));
    }
    lines.push(String::new());
    lines.push("```json".to_owned());
    lines.push(format!("\"{}\": \"^{}\"", hit.name, hit.version));
    lines.push("```".to_owned());
    lines.push(String::new());
    lines.push(format!("`{}`", pnpm_add_command(&hit.name, &hit.version)));
    lines.join("\n")
}

fn crate_subtitle(description: &str, downloads: u64) -> String {
    let downloads = format!("{} downloads", format_downloads(downloads));
    let description = one_line(description);
    if description.is_empty() {
        downloads
    } else {
        format!("{description} · {downloads}")
    }
}

fn format_downloads(count: u64) -> String {
    const UNITS: [(u64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "k")];
    for (unit, suffix) in UNITS {
        if count >= unit {
            let value = count as f64 / unit as f64;
            if (value - value.round()).abs() < 0.05 {
                return format!("{value:.0}{suffix}");
            }
            return format!("{value:.1}{suffix}");
        }
    }
    count.to_string()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_repository(raw: &str) -> Option<String> {
    let mut url = raw.trim().to_owned();
    if url.is_empty() {
        return None;
    }
    if let Some(rest) = url.strip_prefix("git+") {
        url = rest.to_owned();
    }
    if let Some(rest) = url.strip_prefix("ssh://git@") {
        url = format!("https://{rest}");
    }
    if let Some(rest) = url.strip_prefix("git://") {
        url = format!("https://{rest}");
    }
    if let Some(rest) = url.strip_prefix("git@")
        && let Some((host, path)) = rest.split_once(':')
    {
        url = format!("https://{host}/{path}");
    }
    if let Some(stripped) = url.strip_suffix(".git") {
        url = stripped.to_owned();
    }
    if url.starts_with("https://") || url.starts_with("http://") {
        Some(url)
    } else {
        None
    }
}

fn crate_docs_url(name: &str, version: &str, documentation: &str) -> String {
    let docs = documentation.trim();
    if docs.starts_with("https://") || docs.starts_with("http://") {
        docs.to_owned()
    } else {
        format!(
            "https://docs.rs/{}/{}",
            encode_path_segment(name),
            encode_path_segment(version)
        )
    }
}

fn crates_page(name: &str) -> String {
    format!("https://crates.io/crates/{}", encode_path_segment(name))
}

fn npm_page(name: &str) -> String {
    format!("https://www.npmjs.com/package/{name}")
}

fn cargo_add_command(name: &str, version: &str) -> String {
    format!("cargo add {name}@{version}")
}

fn pnpm_add_command(name: &str, version: &str) -> String {
    format!("pnpm add {name}@^{version}")
}

fn manifest_items(kind: RegistryKind, path: &Path, checked: &[CheckedDep]) -> Vec<SearchItem> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(manifest_file_name(kind));
    let outdated: Vec<&CheckedDep> = checked.iter().filter(|dep| is_outdated_dep(dep)).collect();
    let mut items = Vec::new();
    if outdated.len() >= 2 {
        items.push(update_all_item(kind, path, file_name, &outdated));
    }
    if !checked.is_empty() && checked.iter().all(|dep| dep.latest.is_none()) {
        items.push(offline_manifest_item(kind));
    }
    for (index, dep) in checked
        .iter()
        .filter(|dep| is_outdated_dep(dep))
        .enumerate()
    {
        items.push(dep_item(kind, path, file_name, dep, index, true));
    }
    for (index, dep) in checked
        .iter()
        .filter(|dep| !is_outdated_dep(dep))
        .enumerate()
    {
        items.push(dep_item(kind, path, file_name, dep, index, false));
    }
    items
}

fn update_all_item(
    kind: RegistryKind,
    path: &Path,
    file_name: &str,
    outdated: &[&CheckedDep],
) -> SearchItem {
    let names = outdated
        .iter()
        .map(|dep| dep.dep.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let updates = outdated
        .iter()
        .filter_map(|dep| {
            dep.latest
                .as_ref()
                .map(|latest| (dep.dep.name.clone(), latest.clone()))
        })
        .collect::<Vec<_>>();
    let count = updates.len();
    util::draft_item(ItemDraft {
        id: format!("{}:update-all", plugin_id(kind)),
        title: format!("Update All Outdated ({count} packages)"),
        subtitle: format!("{} · {file_name}", util::truncate_chars(&names, 90)),
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: Some(path.display().to_string()),
        preview_text: Some(format!(
            "Rewrite {count} outdated version requirements in {file_name}. Prefixes such as `^`, `~`, and `=` are preserved."
        )),
        badge: Some(count.to_string()),
        score: 4_000_000,
        primary: update_action(kind, "update-all", path, &updates),
        secondary: Vec::new(),
    })
}

fn dep_item(
    kind: RegistryKind,
    path: &Path,
    file_name: &str,
    dep: &CheckedDep,
    index: usize,
    outdated: bool,
) -> SearchItem {
    let name = &dep.dep.name;
    let declared = &dep.dep.version_req;
    let latest = dep.latest.clone().unwrap_or_default();
    let badge = if dep.latest.is_none() {
        "Unknown"
    } else if outdated {
        "Outdated"
    } else {
        "Latest"
    };
    let subtitle = if outdated {
        format!("{declared} → {latest} · {file_name} [{}]", dep.dep.section)
    } else {
        format!("{declared} · {file_name} [{}]", dep.dep.section)
    };
    let primary = if outdated {
        update_action(kind, "update-dep", path, &[(name.clone(), latest.clone())])
    } else {
        ItemAction::CopyText {
            text: declared_copy(kind, name, declared),
        }
    };
    let mut secondary = Vec::new();
    if outdated {
        let command = match kind {
            RegistryKind::Crates => cargo_add_command(name, &latest),
            RegistryKind::Npm => pnpm_add_command(name, &latest),
        };
        let label = match kind {
            RegistryKind::Crates => "Copy cargo add",
            RegistryKind::Npm => "Copy pnpm add",
        };
        secondary.push(util::named(
            "copy-add",
            label,
            "⇧⌘C",
            ItemAction::CopyText { text: command },
        ));
    }
    secondary.push(util::named(
        "open-registry",
        match kind {
            RegistryKind::Crates => "Open crates.io",
            RegistryKind::Npm => "Open npmjs.com",
        },
        "⌘O",
        ItemAction::OpenUrl {
            url: match kind {
                RegistryKind::Crates => crates_page(name),
                RegistryKind::Npm => npm_page(name),
            },
        },
    ));
    let score_base = if outdated { 3_000_000 } else { 2_000_000 };
    util::draft_item(ItemDraft {
        id: format!("{}:dep:{}:{name}", plugin_id(kind), dep.dep.section),
        title: name.clone(),
        subtitle,
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: Some(path.display().to_string()),
        preview_text: Some(if outdated {
            format!("{name} {declared} → {latest} in {file_name}")
        } else {
            format!("{name} {declared} in {file_name}")
        }),
        badge: Some(badge.to_owned()),
        score: score_base - index as i64,
        primary,
        secondary,
    })
}

fn declared_copy(kind: RegistryKind, name: &str, declared: &str) -> String {
    match kind {
        RegistryKind::Crates => format!("{name} = \"{declared}\""),
        RegistryKind::Npm => format!("\"{name}\": \"{declared}\""),
    }
}

fn update_action(
    kind: RegistryKind,
    action_id: &str,
    path: &Path,
    updates: &[(String, String)],
) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: plugin_id(kind).to_owned(),
        action_id: action_id.to_owned(),
        payload: update_payload(path, updates),
    }
}

fn update_payload(path: &Path, updates: &[(String, String)]) -> String {
    let updates = updates
        .iter()
        .map(|(name, version)| serde_json::json!({ "name": name, "version": version }))
        .collect::<Vec<_>>();
    serde_json::json!({
        "manifest": path.display().to_string(),
        "updates": updates,
    })
    .to_string()
}

fn is_outdated_dep(dep: &CheckedDep) -> bool {
    dep.latest
        .as_deref()
        .is_some_and(|latest| is_outdated(&dep.dep.version_req, latest))
}

fn offline_search_item(kind: RegistryKind, query: &str) -> SearchItem {
    let url = browser_search_url(kind, query);
    let title = match kind {
        RegistryKind::Crates => format!("Search crates.io for {query}"),
        RegistryKind::Npm => format!("Search npm for {query}"),
    };
    hint_item(
        &format!("{}:fallback", plugin_id(kind)),
        &title,
        "Offline — open the registry search in your browser",
        ItemAction::OpenUrl { url },
        1_000,
    )
}

fn empty_search_item(kind: RegistryKind, query: &str) -> SearchItem {
    hint_item(
        &format!("{}:empty", plugin_id(kind)),
        &format!("No packages matched \"{query}\""),
        "Open registry search",
        ItemAction::OpenUrl {
            url: browser_search_url(kind, query),
        },
        1_000,
    )
}

fn missing_manifest_item(kind: RegistryKind) -> SearchItem {
    let (title, subtitle, url) = match kind {
        RegistryKind::Crates => (
            "No Cargo.toml in the current context",
            "Select a Cargo.toml, open a Rust project, or search with a crate name",
            "https://crates.io",
        ),
        RegistryKind::Npm => (
            "No package.json in the current context",
            "Select a package.json, open a Node project, or search with a package name",
            "https://www.npmjs.com",
        ),
    };
    hint_item(
        &format!("{}:missing", plugin_id(kind)),
        title,
        subtitle,
        ItemAction::OpenUrl {
            url: url.to_owned(),
        },
        1_000,
    )
}

fn unreadable_manifest_item(kind: RegistryKind, path: &Path) -> SearchItem {
    hint_item(
        &format!("{}:unreadable", plugin_id(kind)),
        &format!("Could not read {}", manifest_file_name(kind)),
        &path.display().to_string(),
        ItemAction::OpenPath {
            path: path.display().to_string(),
        },
        1_000,
    )
}

fn no_deps_item(kind: RegistryKind, path: &Path) -> SearchItem {
    hint_item(
        &format!("{}:no-deps", plugin_id(kind)),
        &format!("No registry dependencies in {}", manifest_file_name(kind)),
        "Path, git, workspace, and file dependencies are skipped",
        ItemAction::OpenPath {
            path: path.display().to_string(),
        },
        1_000,
    )
}

fn offline_manifest_item(kind: RegistryKind) -> SearchItem {
    let (title, url) = match kind {
        RegistryKind::Crates => ("Registry unreachable", "https://crates.io"),
        RegistryKind::Npm => ("Registry unreachable", "https://www.npmjs.com"),
    };
    hint_item(
        &format!("{}:offline", plugin_id(kind)),
        title,
        "Offline — showing declared versions only",
        ItemAction::OpenUrl {
            url: url.to_owned(),
        },
        3_500_000,
    )
}

fn hint_item(id: &str, title: &str, subtitle: &str, action: ItemAction, score: i64) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "code".to_owned(),
        path: None,
        preview_text: Some(subtitle.to_owned()),
        badge: None,
        score,
        primary: action,
        secondary: Vec::new(),
    })
}

fn apply_limit(mut items: Vec<SearchItem>, limit: usize) -> Vec<SearchItem> {
    items.truncate(util::effective_limit(limit));
    items
}

fn plugin_id(kind: RegistryKind) -> &'static str {
    match kind {
        RegistryKind::Crates => "crate-registry",
        RegistryKind::Npm => "npm-registry",
    }
}

fn manifest_file_name(kind: RegistryKind) -> &'static str {
    match kind {
        RegistryKind::Crates => "Cargo.toml",
        RegistryKind::Npm => "package.json",
    }
}

fn parse_manifest(kind: RegistryKind, content: &str) -> Vec<DeclaredDep> {
    match kind {
        RegistryKind::Crates => parse_cargo_toml_deps(content),
        RegistryKind::Npm => parse_package_json_deps(content),
    }
}

pub(crate) fn cap_declared_deps(mut deps: Vec<DeclaredDep>) -> Vec<DeclaredDep> {
    deps.truncate(MAX_INSPECT_DEPS);
    deps
}

pub(crate) fn resolve_manifest_path(
    manifest_name: &str,
    active_dir: Option<&Path>,
    selected_files: &[PathBuf],
) -> Option<PathBuf> {
    if let Some(path) = selected_files
        .iter()
        .find(|path| path.ends_with(manifest_name))
    {
        return Some(path.clone());
    }
    let directory = active_dir?;
    let candidate = directory.join(manifest_name);
    candidate.is_file().then_some(candidate)
}

pub(crate) fn parse_cargo_toml_deps(content: &str) -> Vec<DeclaredDep> {
    scan_cargo_deps(content)
        .into_iter()
        .map(|dep| DeclaredDep {
            name: dep.name,
            version_req: dep.version_req,
            section: dep.section,
        })
        .collect()
}

pub(crate) fn parse_package_json_deps(content: &str) -> Vec<DeclaredDep> {
    scan_package_json(content)
        .into_iter()
        .map(|dep| DeclaredDep {
            name: dep.name,
            version_req: dep.version_req,
            section: dep.section,
        })
        .collect()
}

pub(crate) fn update_cargo_toml_versions(
    content: &str,
    updates: &[(String, String)],
) -> (String, usize) {
    apply_version_updates(content, &scan_cargo_deps(content), updates)
}

pub(crate) fn update_package_json_versions(
    content: &str,
    updates: &[(String, String)],
) -> (String, usize) {
    apply_version_updates(content, &scan_package_json(content), updates)
}

fn apply_version_updates(
    content: &str,
    deps: &[ManifestDep],
    updates: &[(String, String)],
) -> (String, usize) {
    let map = update_map(updates);
    let mut edits = Vec::new();
    for dep in deps {
        let Some(latest) = map.get(dep.name.as_str()) else {
            continue;
        };
        if canonical_version(latest).is_empty() {
            continue;
        }
        let Some(old) = content.get(dep.inner.clone()) else {
            continue;
        };
        if old != dep.version_req {
            continue;
        }
        let styled = restyle(old, latest);
        if styled != old {
            edits.push((dep.inner.start, dep.inner.end, styled));
        }
    }
    apply_edits(content, edits)
}

fn update_map(updates: &[(String, String)]) -> HashMap<&str, &str> {
    updates
        .iter()
        .map(|(name, version)| (name.as_str(), version.as_str()))
        .collect()
}

fn apply_edits(content: &str, mut edits: Vec<(usize, usize, String)>) -> (String, usize) {
    edits.sort_by_key(|edit| edit.0);
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    let mut count = 0;
    for (start, end, text) in edits {
        if start < cursor || end > content.len() || start > end {
            continue;
        }
        out.push_str(&content[cursor..start]);
        out.push_str(&text);
        cursor = end;
        count += 1;
    }
    out.push_str(&content[cursor..]);
    (out, count)
}

fn restyle(old_req: &str, latest: &str) -> String {
    let trimmed = old_req.trim();
    let prefix = operator_prefix(trimmed);
    let spaced = !prefix.is_empty() && trimmed[prefix.len()..].starts_with(char::is_whitespace);
    let version = canonical_version(latest);
    if spaced {
        format!("{prefix} {version}")
    } else {
        format!("{prefix}{version}")
    }
}

fn canonical_version(latest: &str) -> String {
    strip_operator(latest.trim())
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned()
}

fn operator_prefix(req: &str) -> &str {
    let req = req.trim();
    for prefix in [">>=", ">=", "<=", "==", "^", "~", "=", ">", "<"] {
        if req.starts_with(prefix) {
            return prefix;
        }
    }
    ""
}

fn strip_operator(req: &str) -> &str {
    let req = req.trim();
    for prefix in [">>=", ">=", "<=", "==", "^", "~", "=", ">", "<"] {
        if let Some(rest) = req.strip_prefix(prefix) {
            return rest.trim_start();
        }
    }
    req
}

pub(crate) fn is_outdated(declared_req: &str, latest: &str) -> bool {
    let Some(declared) = parse_requirement_version(declared_req) else {
        return false;
    };
    let Some(latest) = parse_semver(latest) else {
        return false;
    };
    semver_is_newer(&latest, &declared)
}

fn parse_requirement_version(req: &str) -> Option<SemVer> {
    let trimmed = req.trim();
    if trimmed.is_empty() || trimmed == "*" || trimmed.eq_ignore_ascii_case("latest") {
        return None;
    }
    let stripped = strip_operator(trimmed).trim();
    if stripped.is_empty()
        || stripped.contains('*')
        || stripped.contains('x')
        || stripped.contains('X')
    {
        return None;
    }
    let token = stripped.split_whitespace().next().unwrap_or(stripped);
    let token = token.split(',').next().unwrap_or(token).trim();
    parse_semver(token)
}

fn parse_semver(raw: &str) -> Option<SemVer> {
    let raw = raw.trim().trim_start_matches(['v', 'V']);
    if raw.is_empty() {
        return None;
    }
    let (core, pre) = match raw.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (raw, None),
    };
    let core = core.split('+').next().unwrap_or(core);
    if core.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for piece in core.split('.') {
        if piece.is_empty() || !piece.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        parts.push(piece.parse().ok()?);
    }
    let pre = if let Some(pre) = pre {
        let pre = pre.split('+').next().unwrap_or(pre);
        pre.split('.')
            .filter(|segment| !segment.is_empty())
            .map(|segment| {
                let numeric = segment.chars().all(|ch| ch.is_ascii_digit());
                if numeric && !(segment.len() > 1 && segment.starts_with('0')) {
                    PreSeg::Num(segment.parse().unwrap_or(0))
                } else {
                    PreSeg::Text(segment.to_owned())
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    Some(SemVer { parts, pre })
}

fn semver_is_newer(latest: &SemVer, declared: &SemVer) -> bool {
    cmp_semver(latest, declared) == Ordering::Greater
}

fn cmp_semver(left: &SemVer, right: &SemVer) -> Ordering {
    let len = left.parts.len().max(right.parts.len());
    for index in 0..len {
        let left_part = left.parts.get(index).copied().unwrap_or(0);
        let right_part = right.parts.get(index).copied().unwrap_or(0);
        if left_part != right_part {
            return left_part.cmp(&right_part);
        }
    }
    match (left.pre.is_empty(), right.pre.is_empty()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (true, true) => Ordering::Equal,
        (false, false) => cmp_pre(&left.pre, &right.pre),
    }
}

fn cmp_pre(left: &[PreSeg], right: &[PreSeg]) -> Ordering {
    let len = left.len().min(right.len());
    for index in 0..len {
        let order = match (&left[index], &right[index]) {
            (PreSeg::Num(left), PreSeg::Num(right)) => left.cmp(right),
            (PreSeg::Text(left), PreSeg::Text(right)) => left.cmp(right),
            (PreSeg::Num(_), PreSeg::Text(_)) => Ordering::Less,
            (PreSeg::Text(_), PreSeg::Num(_)) => Ordering::Greater,
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

fn scan_cargo_deps(content: &str) -> Vec<ManifestDep> {
    let lines = source_lines(content);
    let mut section: Option<&'static str> = None;
    let mut index = 0;
    let mut found = Vec::new();
    while index < lines.len() {
        let line = lines[index];
        match classify_header(line.text) {
            Header::Section(next) => {
                section = next;
                index += 1;
                continue;
            }
            Header::NotHeader => {}
        }
        let Some(section_name) = section else {
            index += 1;
            continue;
        };
        let Some((name, _at, kind)) = assignment_rhs_start(line.text) else {
            index += 1;
            continue;
        };
        if kind == b'{' {
            let mut depth = structural_brace_delta(line.text);
            let mut block = vec![line];
            let mut end = index;
            while depth > 0 && end + 1 < lines.len() {
                end += 1;
                depth += structural_brace_delta(lines[end].text);
                block.push(lines[end]);
            }
            if let Some(dep) = dep_from_table(section_name, &name, &block) {
                found.push(dep);
            }
            index = end + 1;
            continue;
        }
        if (kind == b'"' || kind == b'\'')
            && let Some(dep) = dep_from_plain(section_name, line)
        {
            found.push(dep);
        }
        index += 1;
    }
    found
}

fn source_lines(content: &str) -> Vec<SrcLine<'_>> {
    let mut lines = Vec::new();
    let bytes = content.as_bytes();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\n' {
            let mut end = index;
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
            lines.push(SrcLine {
                abs: start,
                text: &content[start..end],
            });
            index += 1;
            start = index;
        } else {
            index += 1;
        }
    }
    if start < bytes.len() {
        lines.push(SrcLine {
            abs: start,
            text: &content[start..],
        });
    }
    lines
}

fn classify_header(line: &str) -> Header {
    let code = strip_toml_comment(line).trim();
    if code.len() < 3 || !code.starts_with('[') || !code.ends_with(']') {
        return Header::NotHeader;
    }
    if code.starts_with("[[") {
        return Header::Section(None);
    }
    let inner = code[1..code.len() - 1].trim();
    let compact: String = inner.chars().filter(|ch| !ch.is_whitespace()).collect();
    let section = match compact.as_str() {
        "dependencies" => Some("dependencies"),
        "dev-dependencies" => Some("dev-dependencies"),
        "build-dependencies" => Some("build-dependencies"),
        "workspace.dependencies" => Some("workspace.dependencies"),
        _ => None,
    };
    Header::Section(section)
}

fn assignment_rhs_start(line: &str) -> Option<(String, usize, u8)> {
    let bytes = line.as_bytes();
    let mut index = skip_ascii_ws(bytes, 0);
    if matches!(bytes.get(index), Some(b'#' | b'[')) {
        return None;
    }
    let (name, next) = read_bare_or_quoted_key(bytes, index)?;
    index = skip_ascii_ws(bytes, next);
    if bytes.get(index) != Some(&b'=') {
        return None;
    }
    index = skip_ascii_ws(bytes, index + 1);
    let kind = *bytes.get(index)?;
    Some((name, index, kind))
}

fn dep_from_plain(section: &str, line: SrcLine<'_>) -> Option<ManifestDep> {
    let bytes = line.text.as_bytes();
    let mut index = skip_ascii_ws(bytes, 0);
    let (name, next) = read_bare_or_quoted_key(bytes, index)?;
    index = skip_ascii_ws(bytes, next);
    if bytes.get(index) != Some(&b'=') {
        return None;
    }
    index = skip_ascii_ws(bytes, index + 1);
    if !matches!(bytes.get(index), Some(b'"' | b'\'')) {
        return None;
    }
    let (end, _) = parse_toml_string(bytes, index)?;
    let (rel_start, rel_end) = quoted_inner(bytes, index, end)?;
    let version_req = line.text.get(rel_start..rel_end)?.to_owned();
    if version_req.is_empty() {
        return None;
    }
    Some(ManifestDep {
        name,
        section: section.to_owned(),
        version_req,
        inner: (line.abs + rel_start)..(line.abs + rel_end),
    })
}

fn dep_from_table(section: &str, name: &str, lines: &[SrcLine<'_>]) -> Option<ManifestDep> {
    if name.is_empty() {
        return None;
    }
    let mut depth = 0i32;
    let mut skip = false;
    let mut version = None;
    for line in lines {
        scan_table_line(*line, &mut depth, &mut skip, &mut version);
    }
    if skip {
        return None;
    }
    let (inner, version_req) = version?;
    if version_req.is_empty() {
        return None;
    }
    Some(ManifestDep {
        name: name.to_owned(),
        section: section.to_owned(),
        version_req,
        inner,
    })
}

fn scan_table_line(
    line: SrcLine<'_>,
    depth: &mut i32,
    skip: &mut bool,
    version: &mut Option<(Range<usize>, String)>,
) {
    let bytes = line.text.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\t' | b',' => index += 1,
            b'#' => break,
            b'{' => {
                *depth += 1;
                index += 1;
            }
            b'}' => {
                *depth -= 1;
                index += 1;
            }
            b'[' => index = skip_brackets(bytes, index),
            b'"' | b'\'' => {
                if *depth == 1
                    && let Some(next) = take_table_key(line, index, skip, version)
                    && next > index
                {
                    index = next;
                    continue;
                }
                index = match parse_toml_string(bytes, index) {
                    Some((next, _)) if next > index => next,
                    _ => index + 1,
                };
            }
            _ => {
                if *depth == 1
                    && let Some(next) = take_table_key(line, index, skip, version)
                    && next > index
                {
                    index = next;
                    continue;
                }
                index += utf8_width(bytes[index]);
            }
        }
    }
}

fn take_table_key(
    line: SrcLine<'_>,
    index: usize,
    skip: &mut bool,
    version: &mut Option<(Range<usize>, String)>,
) -> Option<usize> {
    let bytes = line.text.as_bytes();
    let (key, after_key) = read_bare_or_quoted_key(bytes, index)?;
    let mut cursor = skip_ascii_ws(bytes, after_key);
    if bytes.get(cursor) != Some(&b'=') {
        return None;
    }
    cursor = skip_ascii_ws(bytes, cursor + 1);
    match key.as_str() {
        "path" | "git" => *skip = true,
        "workspace" => {
            if bytes
                .get(cursor..)
                .is_some_and(|rest| rest.starts_with(b"true"))
            {
                *skip = true;
            }
        }
        "version" if version.is_none() => {
            if matches!(bytes.get(cursor), Some(b'"' | b'\''))
                && let Some((end, _)) = parse_toml_string(bytes, cursor)
            {
                if let Some((rel_start, rel_end)) = quoted_inner(bytes, cursor, end)
                    && let Some(raw) = line.text.get(rel_start..rel_end)
                {
                    *version = Some(((line.abs + rel_start)..(line.abs + rel_end), raw.to_owned()));
                }
                if end > index {
                    return Some(end);
                }
            }
        }
        _ => {}
    }
    (cursor > index).then_some(cursor)
}

fn structural_brace_delta(line: &str) -> i32 {
    let bytes = line.as_bytes();
    let mut index = 0;
    let mut delta = 0i32;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => break,
            },
            b'#' => break,
            b'{' => {
                delta += 1;
                index += 1;
            }
            b'}' => {
                delta -= 1;
                index += 1;
            }
            other => index += utf8_width(other),
        }
    }
    delta
}

fn strip_toml_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => return line,
            },
            b'#' => return &line[..index],
            other => index += utf8_width(other),
        }
    }
    line
}

fn skip_brackets(bytes: &[u8], start: usize) -> usize {
    if bytes.get(start) != Some(&b'[') {
        return (start + 1).min(bytes.len());
    }
    let mut depth = 0i32;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => match parse_toml_string(bytes, index) {
                Some((next, _)) if next > index => index = next,
                _ => index += 1,
            },
            b'[' => {
                depth += 1;
                index += 1;
            }
            b']' => {
                depth -= 1;
                index += 1;
                if depth == 0 {
                    return index;
                }
            }
            other => index += utf8_width(other),
        }
    }
    bytes.len()
}

fn read_bare_or_quoted_key(bytes: &[u8], index: usize) -> Option<(String, usize)> {
    if index >= bytes.len() {
        return None;
    }
    if bytes[index] == b'"' || bytes[index] == b'\'' {
        let (next, decoded) = parse_toml_string(bytes, index)?;
        if decoded.is_empty() {
            return None;
        }
        return Some((decoded, next));
    }
    if !is_key_byte(bytes[index]) {
        return None;
    }
    let start = index;
    let mut end = index + 1;
    while end < bytes.len() && is_key_byte(bytes[end]) {
        end += 1;
    }
    let name = std::str::from_utf8(&bytes[start..end]).ok()?.to_owned();
    Some((name, end))
}

fn is_key_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn parse_toml_string(bytes: &[u8], start: usize) -> Option<(usize, String)> {
    let quote = *bytes.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let triple = bytes.get(start + 1) == Some(&quote) && bytes.get(start + 2) == Some(&quote);
    if triple {
        let mut index = start + 3;
        let mut out = String::new();
        while index + 2 < bytes.len() {
            if bytes[index] == quote && bytes[index + 1] == quote && bytes[index + 2] == quote {
                return Some((index + 3, out));
            }
            let width = utf8_width(bytes[index]);
            if index + width > bytes.len() {
                return None;
            }
            out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
            index += width;
        }
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < bytes.len() {
        if bytes[index] == quote {
            return Some((index + 1, out));
        }
        if quote == b'"' && bytes[index] == b'\\' {
            let escaped = *bytes.get(index + 1)?;
            match escaped {
                b'n' => out.push('\n'),
                b't' => out.push('\t'),
                b'r' => out.push('\r'),
                b'\\' => out.push('\\'),
                b'"' => out.push('"'),
                other => out.push(other as char),
            }
            index += 2;
            continue;
        }
        let width = utf8_width(bytes[index]);
        if index + width > bytes.len() {
            return None;
        }
        out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
        index += width;
    }
    None
}

fn quoted_inner(bytes: &[u8], start: usize, end: usize) -> Option<(usize, usize)> {
    if end < start + 2 {
        return None;
    }
    let quote = bytes[start];
    let triple = end >= start + 6
        && bytes.get(start + 1) == Some(&quote)
        && bytes.get(start + 2) == Some(&quote);
    if triple {
        Some((start + 3, end - 3))
    } else {
        Some((start + 1, end - 1))
    }
}

fn scan_package_json(content: &str) -> Vec<ManifestDep> {
    let bytes = content.as_bytes();
    let mut index = 0;
    let mut stack: Vec<JsonFrame> = Vec::new();
    let mut pending: Option<String> = None;
    let mut found = Vec::new();
    while index < bytes.len() {
        match bytes[index] {
            b' ' | b'\t' | b'\n' | b'\r' | b',' | b':' => index += 1,
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index += 2;
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index += 2;
                while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/')
                {
                    index += 1;
                }
                index = (index + 2).min(bytes.len());
            }
            b'{' => {
                stack.push(JsonFrame::Object {
                    key: pending.take(),
                });
                index += 1;
            }
            b'[' => {
                pending = None;
                stack.push(JsonFrame::Array);
                index += 1;
            }
            b'}' | b']' => {
                stack.pop();
                pending = None;
                index += 1;
            }
            b'"' => {
                let Some((end, _decoded)) = parse_json_string(bytes, index) else {
                    break;
                };
                if end <= index {
                    break;
                }
                let next = peek_non_ws(bytes, end);
                let in_object = matches!(stack.last(), Some(JsonFrame::Object { .. }));
                if in_object && next == Some(b':') {
                    let key = content.get(index + 1..end - 1).unwrap_or("").to_owned();
                    pending = Some(decode_json_string_raw(&key));
                } else if let Some(key) = pending.take()
                    && let Some(section) = dependency_section(&stack)
                {
                    let rel_start = index + 1;
                    let rel_end = end - 1;
                    if let Some(raw) = content.get(rel_start..rel_end)
                        && is_npm_registry_req(raw)
                    {
                        found.push(ManifestDep {
                            name: key,
                            section: section.to_owned(),
                            version_req: raw.to_owned(),
                            inner: rel_start..rel_end,
                        });
                    }
                }
                index = end;
            }
            other => index += utf8_width(other),
        }
    }
    found
}

fn decode_json_string_raw(raw: &str) -> String {
    parse_json_string(format!("\"{raw}\"").as_bytes(), 0)
        .map(|(_, decoded)| decoded)
        .unwrap_or_else(|| raw.to_owned())
}

fn dependency_section(stack: &[JsonFrame]) -> Option<&'static str> {
    if stack.len() != 2 {
        return None;
    }
    let JsonFrame::Object { key: Some(key) } = &stack[1] else {
        return None;
    };
    match key.as_str() {
        "dependencies" => Some("dependencies"),
        "devDependencies" => Some("devDependencies"),
        _ => None,
    }
}

fn is_npm_registry_req(req: &str) -> bool {
    let lower = req.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    !(lower.starts_with("workspace:")
        || lower.starts_with("file:")
        || lower.starts_with("git+")
        || lower.starts_with("link:"))
}

fn peek_non_ws(bytes: &[u8], mut index: usize) -> Option<u8> {
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t' | b'\n' | b'\r') {
        index += 1;
    }
    bytes.get(index).copied()
}

fn parse_json_string(bytes: &[u8], start: usize) -> Option<(usize, String)> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => {
                let escaped = *bytes.get(index + 1)?;
                match escaped {
                    b'"' | b'\\' | b'/' => out.push(escaped as char),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        if index + 6 > bytes.len() {
                            return None;
                        }
                        let hex = std::str::from_utf8(&bytes[index + 2..index + 6]).ok()?;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        index += 6;
                        continue;
                    }
                    _ => return None,
                }
                index += 2;
            }
            b'"' => return Some((index + 1, out)),
            other => {
                let width = utf8_width(other);
                if index + width > bytes.len() {
                    return None;
                }
                out.push_str(std::str::from_utf8(&bytes[index..index + width]).ok()?);
                index += width;
            }
        }
    }
    None
}

fn skip_ascii_ws(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
        index += 1;
    }
    index
}

fn utf8_width(first: u8) -> usize {
    match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use spark_core::{ItemAction, QueryContext};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::util::BuiltinPlugin;

    fn dep(name: &str, version: &str, section: &str) -> DeclaredDep {
        DeclaredDep {
            name: name.to_owned(),
            version_req: version.to_owned(),
            section: section.to_owned(),
        }
    }

    fn query_ctx(trigger: &str, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                trigger.to_owned()
            } else {
                format!("{trigger} {terms}")
            },
            trigger: Some(trigger.to_owned()),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    fn copied(action: &ItemAction) -> &str {
        match action {
            ItemAction::CopyText { text } => text,
            other => panic!("expected copy, got {other:?}"),
        }
    }

    fn opened(action: &ItemAction) -> &str {
        match action {
            ItemAction::OpenUrl { url } => url,
            other => panic!("expected url, got {other:?}"),
        }
    }

    fn executed(action: &ItemAction) -> (&str, &str, &str) {
        match action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => (plugin_id, action_id, payload),
            other => panic!("expected plugin action, got {other:?}"),
        }
    }

    fn labels(item: &SearchItem) -> Vec<&str> {
        item.secondary_actions
            .iter()
            .map(|action| action.label.as_str())
            .collect()
    }

    #[test]
    fn plugin_metadata_matches_the_registry_contract() {
        let crates = CrateRegistryPlugin::new();
        let meta = BuiltinPlugin::meta(&crates);
        assert_eq!(meta.id, "crate-registry");
        assert_eq!(meta.name, "Crates.io");
        assert_eq!(meta.trigger, "crate");
        assert_eq!(meta.icon_key, "code");
        assert_eq!(meta.accent_hex, "#DEA584");
        assert_eq!(meta.category, "Developer");
        assert_eq!(
            meta.placeholder,
            "Search crates.io (or empty to check Cargo.toml updates)"
        );
        assert_eq!(meta.debounce_ms, 200);
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(6));
        assert_eq!(CACHE_TTL, Duration::from_secs(60));

        let npm = NpmRegistryPlugin::new();
        let meta = BuiltinPlugin::meta(&npm);
        assert_eq!(meta.id, "npm-registry");
        assert_eq!(meta.name, "npm Registry");
        assert_eq!(meta.trigger, "npm");
        assert_eq!(meta.icon_key, "code");
        assert_eq!(meta.accent_hex, "#CB3837");
        assert_eq!(meta.category, "Developer");
        assert_eq!(
            meta.placeholder,
            "Search npm packages (or empty to check package.json updates)"
        );
        assert_eq!(meta.debounce_ms, 200);
    }

    #[test]
    fn registry_cache_ttl_is_sixty_seconds() {
        let now = Instant::now();
        let fresh = now.checked_sub(Duration::from_secs(59)).unwrap();
        let stale = now.checked_sub(Duration::from_secs(61)).unwrap();
        assert!(cache_fresh(fresh, now, CACHE_TTL));
        assert!(!cache_fresh(stale, now, CACHE_TTL));
    }

    #[test]
    fn dependency_lookups_are_capped_at_twenty_four() {
        let deps: Vec<_> = (0..30)
            .map(|index| dep(&format!("dep{index}"), "0.1.0", "dependencies"))
            .collect();
        let capped = cap_declared_deps(deps);
        assert_eq!(capped.len(), 24);
        assert_eq!(capped[0].name, "dep0");
        assert_eq!(capped[23].name, "dep23");
    }

    #[test]
    fn resolve_manifest_path_prefers_selection_then_active_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cargo = dir.path().join("Cargo.toml");
        std::fs::write(&cargo, "[dependencies]\n").unwrap();
        let nested = dir.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let selected = nested.join("Cargo.toml");
        std::fs::write(&selected, "[dependencies]\n").unwrap();
        assert_eq!(
            resolve_manifest_path(
                "Cargo.toml",
                Some(dir.path()),
                std::slice::from_ref(&selected),
            ),
            Some(selected)
        );
        assert_eq!(
            resolve_manifest_path("Cargo.toml", Some(dir.path()), &[]),
            Some(cargo)
        );
        let missing = dir.path().join("missing").join("package.json");
        assert_eq!(
            resolve_manifest_path(
                "package.json",
                Some(dir.path()),
                std::slice::from_ref(&missing),
            ),
            Some(missing)
        );
        assert_eq!(
            resolve_manifest_path("package.json", Some(dir.path()), &[]),
            None
        );
    }

    #[test]
    fn parse_cargo_toml_deps_reads_registry_versions_and_skips_path_git_workspace() {
        let content = r#"
[package]
name = "demo"
version = "0.1.0" # not a dependency

[dependencies]
serde = "1.0" # json
tokio = { version = "1.40", features = ["rt", "macros"] }
local = { path = "../local" }
gitdep = { git = "https://github.com/example/demo", version = "0.1.0" }
shared = { workspace = true }
both = { version = "1.0", path = "x" }
quoted = '2.1'
multi = {
    version = "3.1.4",
    features = ["a"],
}

[dev-dependencies]
pretty_assertions = "1.4"

[build-dependencies]
cc = "1"

[workspace]
members = ["crates/*"]

[workspace.dependencies]
anyhow = "1.0.80"
# comment
winapi = { version = "0.3", features = ["winuser"] }

[target.'cfg(windows)'.dependencies]
windows-sys = "0.52"
"#;
        assert_eq!(
            parse_cargo_toml_deps(content),
            vec![
                dep("serde", "1.0", "dependencies"),
                dep("tokio", "1.40", "dependencies"),
                dep("quoted", "2.1", "dependencies"),
                dep("multi", "3.1.4", "dependencies"),
                dep("pretty_assertions", "1.4", "dev-dependencies"),
                dep("cc", "1", "build-dependencies"),
                dep("anyhow", "1.0.80", "workspace.dependencies"),
                dep("winapi", "0.3", "workspace.dependencies"),
            ]
        );
    }

    #[test]
    fn parse_package_json_deps_reads_both_sections_and_skips_local_protocols() {
        let pretty = r#"
{
  "name": "demo",
  "version": "0.1.0",
  "dependencies": {
    "react": "^19.0.0",
    "left-pad": "~1.2.0",
    "local-pkg": "file:../local",
    "linked": "link:../x",
    "ws-proto": "workspace:*",
    "gitty": "git+https://example.com/gitty.git"
  },
  "devDependencies": {
    "vitest": "=2.0.0"
  }
}
"#;
        assert_eq!(
            parse_package_json_deps(pretty),
            vec![
                dep("react", "^19.0.0", "dependencies"),
                dep("left-pad", "~1.2.0", "dependencies"),
                dep("vitest", "=2.0.0", "devDependencies"),
            ]
        );
        let compact = r#"{"dependencies":{"react":"^1.2.3","local":"file:x"}}"#;
        assert_eq!(
            parse_package_json_deps(compact),
            vec![dep("react", "^1.2.3", "dependencies")]
        );
    }

    #[test]
    fn is_outdated_compares_partial_and_operator_requirements() {
        let cases = [
            ("1", "1.0.0", false),
            ("1", "1.2.0", true),
            ("1.40", "1.40.0", false),
            ("1.40", "1.40.1", true),
            ("1.40.0", "1.40.0", false),
            ("1.40.0", "1.45.0", true),
            ("1.46.0", "1.45.0", false),
            ("^19.0.0", "19.0.0", false),
            ("^19.0.0", "19.2.0", true),
            ("~2.1.0", "2.1.3", true),
            ("~2.1.3", "2.1.3", false),
            ("=0.3.0", "0.3.0", false),
            ("=0.3.0", "0.3.1", true),
            (">=1.2.3", "1.2.3", false),
            (">=1.2.3", "2.0.0", true),
            ("v1.2.3", "1.2.3", false),
            ("^1.0.0-alpha.1", "1.0.0-alpha.1", false),
            ("^1.0.0-alpha.1", "1.0.0", true),
            ("1.0.0", "1.0.0-alpha", false),
            ("*", "9.0.0", false),
        ];
        for (requirement, latest, expected) in cases {
            assert_eq!(
                is_outdated(requirement, latest),
                expected,
                "{requirement} vs {latest}"
            );
        }
    }

    #[test]
    fn update_cargo_toml_versions_preserves_comments_features_and_prefixes() {
        let content = "\
[package]
name = \"demo\"
version = \"0.1.0\" # leave me

[dependencies]
serde = \"^1.0.0\" # serializer
tokio = { version = \"~1.40.0\", features = [\"version\", \"macros\"] } # runtime
local = { path = \"../local\", version = \"0.1.0\" }
remote = { git = \"https://example.com/demo.git\", version = \"1.0.0\" }
shared = { workspace = true }
anyhow = {
    version = \">=1.0.80\",
    features = [],
}

[dev-dependencies]
pretty = \"=1.4.0\"
";
        let updates = [
            ("serde".to_owned(), "1.0.210".to_owned()),
            ("tokio".to_owned(), "1.45.0".to_owned()),
            ("local".to_owned(), "9.9.9".to_owned()),
            ("remote".to_owned(), "9.9.9".to_owned()),
            ("shared".to_owned(), "9.9.9".to_owned()),
            ("anyhow".to_owned(), "1.0.95".to_owned()),
            ("pretty".to_owned(), "1.5.0".to_owned()),
        ];
        let (updated, count) = update_cargo_toml_versions(content, &updates);
        assert_eq!(count, 4);
        assert_eq!(
            updated,
            "\
[package]
name = \"demo\"
version = \"0.1.0\" # leave me

[dependencies]
serde = \"^1.0.210\" # serializer
tokio = { version = \"~1.45.0\", features = [\"version\", \"macros\"] } # runtime
local = { path = \"../local\", version = \"0.1.0\" }
remote = { git = \"https://example.com/demo.git\", version = \"1.0.0\" }
shared = { workspace = true }
anyhow = {
    version = \">=1.0.95\",
    features = [],
}

[dev-dependencies]
pretty = \"=1.5.0\"
"
        );
        let (same, unchanged) =
            update_cargo_toml_versions(&updated, &[("serde".to_owned(), "1.0.210".to_owned())]);
        assert_eq!(unchanged, 0);
        assert_eq!(same, updated);

        let crlf = "[dependencies]\r\nserde = \"^1.0.0\"\r\n";
        let (updated, count) =
            update_cargo_toml_versions(crlf, &[("serde".to_owned(), "1.2.3".to_owned())]);
        assert_eq!(count, 1);
        assert_eq!(updated, "[dependencies]\r\nserde = \"^1.2.3\"\r\n");
    }

    #[test]
    fn update_package_json_versions_preserves_formatting_and_prefixes() {
        let content = r#"
{
  "name": "demo",
  "version": "0.1.0",
  "dependencies": {
    "react": "^19.0.0",
    "left-pad": "~1.2.0",
    "local-pkg": "file:../local",
    "linked": "link:../x",
    "ws-proto": "workspace:*",
    "gitty": "git+https://example.com/gitty.git"
  },
  "devDependencies": {
    "vitest": "=2.0.0"
  }
}
"#;
        let updates = [
            ("react".to_owned(), "19.1.0".to_owned()),
            ("left-pad".to_owned(), "1.3.0".to_owned()),
            ("local-pkg".to_owned(), "1.0.0".to_owned()),
            ("ws-proto".to_owned(), "1.0.0".to_owned()),
            ("vitest".to_owned(), "2.1.0".to_owned()),
        ];
        let (updated, count) = update_package_json_versions(content, &updates);
        assert_eq!(count, 3);
        assert_eq!(
            updated,
            r#"
{
  "name": "demo",
  "version": "0.1.0",
  "dependencies": {
    "react": "^19.1.0",
    "left-pad": "~1.3.0",
    "local-pkg": "file:../local",
    "linked": "link:../x",
    "ws-proto": "workspace:*",
    "gitty": "git+https://example.com/gitty.git"
  },
  "devDependencies": {
    "vitest": "=2.1.0"
  }
}
"#
        );
        let compact = r#"{"version":"0.1.0","dependencies":{"react":"^1.2.3","local":"file:x"}}"#;
        let (updated, count) =
            update_package_json_versions(compact, &[("react".to_owned(), "9.0.0".to_owned())]);
        assert_eq!(count, 1);
        assert_eq!(
            updated,
            r#"{"version":"0.1.0","dependencies":{"react":"^9.0.0","local":"file:x"}}"#
        );
        let commented =
            "{\n  // ui kit\n  \"dependencies\": {\n    \"react\": \"^19.0.0\" // keep\n  }\n}\n";
        let (updated, count) =
            update_package_json_versions(commented, &[("react".to_owned(), "19.1.0".to_owned())]);
        assert_eq!(count, 1);
        assert_eq!(
            updated,
            "{\n  // ui kit\n  \"dependencies\": {\n    \"react\": \"^19.1.0\" // keep\n  }\n}\n"
        );
    }

    struct MockLog {
        paths: Vec<String>,
        user_agents: Vec<String>,
    }

    async fn spawn_mock() -> (String, Arc<Mutex<MockLog>>, CancellationToken) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let base = format!("http://127.0.0.1:{port}");
        let log = Arc::new(Mutex::new(MockLog {
            paths: Vec::new(),
            user_agents: Vec::new(),
        }));
        let stop = CancellationToken::new();
        let stop_task = stop.clone();
        let log_task = Arc::clone(&log);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = stop_task.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((socket, _)) = accepted else { break };
                        let log = Arc::clone(&log_task);
                        let stop = stop_task.clone();
                        tokio::spawn(handle_mock(socket, log, stop));
                    }
                }
            }
        });
        (base, log, stop)
    }

    async fn handle_mock(
        mut socket: tokio::net::TcpStream,
        log: Arc<Mutex<MockLog>>,
        stop: CancellationToken,
    ) {
        use tokio::io::AsyncWriteExt;
        let request = read_http_request(&mut socket).await.unwrap_or_default();
        let target = request_target(&request);
        let user_agent = header_value(&request, "user-agent");
        {
            let mut guard = log.lock().expect("mock log");
            guard.paths.push(target.clone());
            if !user_agent.is_empty() {
                guard.user_agents.push(user_agent);
            }
        }
        if target.contains("q=slow") || target.contains("text=slow") {
            tokio::select! {
                _ = stop.cancelled() => return,
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
        let (status, body) = mock_response(&target);
        let reason = if status == 200 { "OK" } else { "Not Found" };
        let raw = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = socket.write_all(raw.as_bytes()).await;
        let _ = socket.shutdown().await;
    }

    async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<String> {
        use tokio::io::AsyncReadExt;
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let read = tokio::time::timeout(remaining, socket.read(&mut tmp))
                .await
                .ok()?
                .ok()?;
            if read == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..read]);
            if buf.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
            if buf.len() > 32 * 1024 {
                break;
            }
        }
        String::from_utf8(buf).ok()
    }

    fn request_target(request: &str) -> String {
        request
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("/")
            .to_owned()
    }

    fn header_value(request: &str, name: &str) -> String {
        for line in request.lines() {
            if let Some((key, value)) = line.split_once(':')
                && key.eq_ignore_ascii_case(name)
            {
                return value.trim().to_owned();
            }
        }
        String::new()
    }

    fn percent_decode(input: &str) -> String {
        let bytes = input.as_bytes();
        let mut out = Vec::new();
        let mut index = 0;
        while index < bytes.len() {
            if bytes[index] == b'%' && index + 2 < bytes.len() {
                let Ok(text) = std::str::from_utf8(&bytes[index + 1..index + 3]) else {
                    out.push(bytes[index]);
                    index += 1;
                    continue;
                };
                let Ok(hex) = u8::from_str_radix(text, 16) else {
                    out.push(bytes[index]);
                    index += 1;
                    continue;
                };
                out.push(hex);
                index += 3;
                continue;
            }
            out.push(bytes[index]);
            index += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn mock_response(target: &str) -> (u16, String) {
        let (path, _query) = target.split_once('?').unwrap_or((target, ""));
        let path = percent_decode(path);
        if path == "/api/v1/crates" {
            return (
                200,
                r#"{"crates":[
                    {"name":"serde","max_stable_version":"1.0.210","max_version":"1.0.210","downloads":200000000,"description":"Serialization framework","homepage":"https://serde.rs","repository":"https://github.com/serde-rs/serde","documentation":"https://docs.rs/serde"},
                    {"name":"beta-only","max_stable_version":null,"max_version":"0.2.0-alpha.1","downloads":42,"description":"Preview only","repository":""}
                ]}"#
                    .to_owned(),
            );
        }
        if let Some(name) = path.strip_prefix("/api/v1/crates/") {
            let Some(version) = crate_version(name) else {
                return (404, r#"{"errors":[{"detail":"not found"}]}"#.to_owned());
            };
            let max_version = if name == "tokio" {
                "1.46.0-alpha"
            } else {
                version
            };
            return (
                200,
                format!(
                    r#"{{"crate":{{"max_stable_version":"{version}","max_version":"{max_version}"}}}}"#
                ),
            );
        }
        if path == "/-/v1/search" {
            return (
                200,
                r#"{"objects":[
                    {"package":{"name":"react","version":"19.0.0","description":"React is a JavaScript library","links":{"repository":"git+https://github.com/facebook/react.git","npm":"https://www.npmjs.com/package/react"}}},
                    {"package":{"name":"@types/node","version":"22.10.0","description":"Type definitions","links":{}}}
                ]}"#
                    .to_owned(),
            );
        }
        if let Some(name) = path.strip_suffix("/latest") {
            let name = name.trim_start_matches('/');
            let Some(version) = npm_version(name) else {
                return (404, "{}".to_owned());
            };
            return (200, format!(r#"{{"name":"{name}","version":"{version}"}}"#));
        }
        (404, r#"{"error":"not found"}"#.to_owned())
    }

    fn crate_version(name: &str) -> Option<&'static str> {
        match name {
            "tokio" => Some("1.45.0"),
            "bytes" => Some("1.9.0"),
            "serde" => Some("1.0.210"),
            "temp-dev" => Some("0.2.0"),
            _ => None,
        }
    }

    fn npm_version(name: &str) -> Option<&'static str> {
        match name {
            "react" => Some("19.1.0"),
            "left-pad" => Some("1.3.0"),
            "vitest" => Some("2.0.0"),
            _ => None,
        }
    }

    fn count_path(log: &MockLog, needle: &str) -> usize {
        log.paths
            .iter()
            .filter(|path| path.contains(needle))
            .count()
    }

    const CARGO_MANIFEST: &str = "\
[package]
name = \"demo\"
version = \"0.1.0\"

[dependencies]
# runtime
tokio = { version = \"^1.40.0\", features = [\"macros\"] } # keep
bytes = \"~1.5.0\"
serde = \"1.0.210\"
local = { path = \"local\" }

[dev-dependencies]
temp-dev = \"=0.1.0\"
";

    #[tokio::test]
    async fn crate_search_hits_mock_registry_and_uses_the_ttl_cache() {
        let (base, log, stop) = spawn_mock().await;
        let plugin = CrateRegistryPlugin::with_base(&base, Duration::from_secs(6));
        let cancel = CancellationToken::new();
        let items = plugin.query(&query_ctx("crate", "serde"), &cancel).await;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "serde  v1.0.210");
        assert_eq!(items[0].badge.as_deref(), Some("v1.0.210"));
        assert_eq!(
            items[0].subtitle,
            "Serialization framework · 200M downloads"
        );
        assert_eq!(copied(&items[0].primary_action), "serde = \"1.0.210\"");
        assert_eq!(
            labels(&items[0]),
            vec![
                "Copy cargo add",
                "Open docs.rs",
                "Open crates.io",
                "Open Repository"
            ]
        );
        assert_eq!(
            copied(&items[0].secondary_actions[0].action),
            "cargo add serde@1.0.210"
        );
        assert_eq!(
            opened(&items[0].secondary_actions[1].action),
            "https://docs.rs/serde"
        );
        assert_eq!(
            opened(&items[0].secondary_actions[2].action),
            "https://crates.io/crates/serde"
        );
        assert_eq!(
            opened(&items[0].secondary_actions[3].action),
            "https://github.com/serde-rs/serde"
        );
        let preview = items[0].preview_text.as_deref().unwrap();
        assert!(preview.contains("Serialization framework"));
        assert!(preview.contains("**Latest:** v1.0.210"));
        assert!(preview.contains("```toml"));
        assert!(preview.contains("cargo add serde@1.0.210"));
        assert_eq!(items[1].title, "beta-only  v0.2.0-alpha.1");
        assert_eq!(items[1].subtitle, "Preview only · 42 downloads");
        assert_eq!(labels(&items[1]).len(), 3);

        let again = plugin.query(&query_ctx("crate", "serde"), &cancel).await;
        assert_eq!(again[0].title, items[0].title);
        let guard = log.lock().expect("log");
        assert_eq!(count_path(&guard, "q=serde"), 1);
        assert!(guard.paths.iter().any(|path| path.contains("per_page=8")));
        assert!(
            guard
                .user_agents
                .iter()
                .all(|agent| agent.contains("spark-launcher/0.1.0"))
        );
        drop(guard);
        stop.cancel();
    }

    #[tokio::test]
    async fn npm_search_hits_mock_registry() {
        let (base, log, stop) = spawn_mock().await;
        let plugin = NpmRegistryPlugin::with_base(&base, Duration::from_secs(6));
        let items = plugin
            .query(&query_ctx("npm", "react"), &CancellationToken::new())
            .await;
        assert_eq!(items[0].title, "react  v19.0.0");
        assert_eq!(items[0].subtitle, "React is a JavaScript library");
        assert_eq!(items[0].badge.as_deref(), Some("v19.0.0"));
        assert_eq!(copied(&items[0].primary_action), "\"react\": \"^19.0.0\"");
        assert_eq!(
            labels(&items[0]),
            vec!["Copy pnpm add", "Open npmjs.com", "Open Repository"]
        );
        assert_eq!(
            copied(&items[0].secondary_actions[0].action),
            "pnpm add react@^19.0.0"
        );
        assert_eq!(
            opened(&items[0].secondary_actions[1].action),
            "https://www.npmjs.com/package/react"
        );
        assert_eq!(
            opened(&items[0].secondary_actions[2].action),
            "https://github.com/facebook/react"
        );
        assert_eq!(items[1].title, "@types/node  v22.10.0");
        assert_eq!(labels(&items[1]), vec!["Copy pnpm add", "Open npmjs.com"]);
        let guard = log.lock().expect("log");
        assert!(guard.paths.iter().any(|path| path.contains("text=react")));
        assert!(guard.paths.iter().any(|path| path.contains("size=8")));
        drop(guard);
        stop.cancel();
    }

    #[tokio::test]
    async fn cargo_manifest_check_updates_one_then_all_and_invalidates_cache() {
        let (base, log, stop) = spawn_mock().await;
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("Cargo.toml");
        std::fs::write(&manifest, CARGO_MANIFEST).unwrap();
        let plugin = CrateRegistryPlugin::with_base(&base, Duration::from_secs(6));
        plugin.set_active_context(Some(dir.path().to_path_buf()), vec![manifest.clone()]);
        let cancel = CancellationToken::new();
        let items = plugin.query(&query_ctx("crate", ""), &cancel).await;
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Update All Outdated (3 packages)",
                "tokio",
                "bytes",
                "temp-dev",
                "serde"
            ]
        );
        assert_eq!(items[1].badge.as_deref(), Some("Outdated"));
        assert_eq!(
            items[1].subtitle,
            "^1.40.0 → 1.45.0 · Cargo.toml [dependencies]"
        );
        assert_eq!(
            items[2].subtitle,
            "~1.5.0 → 1.9.0 · Cargo.toml [dependencies]"
        );
        assert_eq!(
            items[3].subtitle,
            "=0.1.0 → 0.2.0 · Cargo.toml [dev-dependencies]"
        );
        assert_eq!(items[4].badge.as_deref(), Some("Latest"));
        assert_eq!(items[4].subtitle, "1.0.210 · Cargo.toml [dependencies]");
        let (plugin_id, action_id, payload) = executed(&items[1].primary_action);
        assert_eq!(plugin_id, "crate-registry");
        assert_eq!(action_id, "update-dep");
        assert!(payload.contains("tokio"));
        assert!(payload.contains("1.45.0"));

        let again = plugin.query(&query_ctx("crate", ""), &cancel).await;
        assert_eq!(again[1].title, "tokio");
        {
            let guard = log.lock().expect("log");
            assert_eq!(count_path(&guard, "/api/v1/crates/tokio"), 1);
        }

        let outcome = plugin
            .execute("update-dep", payload, &cancel)
            .await
            .unwrap();
        assert!(!outcome.close_launcher);
        assert_eq!(
            outcome.toast.as_deref(),
            Some("Updated tokio → 1.45.0 in Cargo.toml")
        );
        let expected_one = CARGO_MANIFEST.replace("^1.40.0", "^1.45.0");
        assert_eq!(std::fs::read_to_string(&manifest).unwrap(), expected_one);

        let refreshed = plugin.query(&query_ctx("crate", ""), &cancel).await;
        {
            let guard = log.lock().expect("log");
            assert!(count_path(&guard, "/api/v1/crates/tokio") >= 2);
        }
        assert_eq!(refreshed[0].title, "Update All Outdated (2 packages)");

        let copy = dir.path().join("fresh");
        std::fs::create_dir(&copy).unwrap();
        let fresh = copy.join("Cargo.toml");
        std::fs::write(&fresh, CARGO_MANIFEST).unwrap();
        plugin.set_active_context(Some(copy), vec![fresh.clone()]);
        let fresh_items = plugin.query(&query_ctx("crate", ""), &cancel).await;
        let (_, action_id, payload) = executed(&fresh_items[0].primary_action);
        assert_eq!(action_id, "update-all");
        let outcome = plugin
            .execute("update-all", payload, &cancel)
            .await
            .unwrap();
        assert!(!outcome.close_launcher);
        assert_eq!(
            outcome.toast.as_deref(),
            Some("Updated 3 dependencies in Cargo.toml")
        );
        let fully = CARGO_MANIFEST
            .replace("^1.40.0", "^1.45.0")
            .replace("~1.5.0", "~1.9.0")
            .replace("=0.1.0", "=0.2.0");
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), fully);
        assert!(fully.contains("features = [\"macros\"]"));
        assert!(fully.contains("# keep"));
        assert!(fully.contains("path = \"local\""));
        stop.cancel();
    }

    #[tokio::test]
    async fn npm_manifest_check_and_update_all() {
        let (base, _log, stop) = spawn_mock().await;
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("package.json");
        let original = r#"{
  "name": "demo",
  "version": "0.1.0",
  "dependencies": {
    "react": "^19.0.0",
    "left-pad": "~1.2.0",
    "local-pkg": "file:../local",
    "ws-proto": "workspace:*"
  },
  "devDependencies": {
    "vitest": "=2.0.0"
  }
}
"#;
        std::fs::write(&manifest, original).unwrap();
        let plugin = NpmRegistryPlugin::with_base(&base, Duration::from_secs(6));
        plugin.set_active_context(None, vec![manifest.clone()]);
        let items = plugin
            .query(&query_ctx("npm", ""), &CancellationToken::new())
            .await;
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "Update All Outdated (2 packages)",
                "react",
                "left-pad",
                "vitest"
            ]
        );
        assert_eq!(
            items[1].subtitle,
            "^19.0.0 → 19.1.0 · package.json [dependencies]"
        );
        assert_eq!(items[3].badge.as_deref(), Some("Latest"));
        let (_, action_id, payload) = executed(&items[0].primary_action);
        assert_eq!(action_id, "update-all");
        let outcome = plugin
            .execute("update-all", payload, &CancellationToken::new())
            .await
            .unwrap();
        assert!(!outcome.close_launcher);
        assert_eq!(
            outcome.toast.as_deref(),
            Some("Updated 2 dependencies in package.json")
        );
        let updated = std::fs::read_to_string(&manifest).unwrap();
        assert!(updated.contains("\"react\": \"^19.1.0\""));
        assert!(updated.contains("\"left-pad\": \"~1.3.0\""));
        assert!(updated.contains("\"vitest\": \"=2.0.0\""));
        assert!(updated.contains("\"version\": \"0.1.0\""));
        assert!(updated.contains("\"local-pkg\": \"file:../local\""));
        assert!(updated.contains("\"ws-proto\": \"workspace:*\""));
        stop.cancel();
    }

    #[tokio::test]
    async fn offline_search_falls_back_to_the_public_registry_page() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let base = format!("http://127.0.0.1:{port}");
        let cancel = CancellationToken::new();
        let crates = CrateRegistryPlugin::with_base(&base, Duration::from_millis(300));
        let items = crates
            .query(&query_ctx("crate", "hello world"), &cancel)
            .await;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Search crates.io for hello world");
        let url = opened(&items[0].primary_action);
        assert!(url.starts_with("https://crates.io/search?q="), "{url}");
        assert!(
            url.contains("hello+world") || url.contains("hello%20world"),
            "{url}"
        );

        let npm = NpmRegistryPlugin::with_base(&base, Duration::from_millis(300));
        let items = npm.query(&query_ctx("npm", "left pad"), &cancel).await;
        let url = opened(&items[0].primary_action);
        assert!(url.starts_with("https://www.npmjs.com/search?q="), "{url}");
        assert!(
            url.contains("left+pad") || url.contains("left%20pad"),
            "{url}"
        );
    }

    #[tokio::test]
    async fn search_is_cancelled_without_waiting_for_the_registry() {
        let (base, _log, stop) = spawn_mock().await;
        let plugin = CrateRegistryPlugin::with_base(&base, Duration::from_secs(6));
        let cancel = CancellationToken::new();
        let killer = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(80)).await;
            killer.cancel();
        });
        let started = Instant::now();
        let items = plugin.query(&query_ctx("crate", "slow"), &cancel).await;
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancellation took {:?}",
            started.elapsed()
        );
        assert!(items.is_empty());
        stop.cancel();
    }

    #[tokio::test]
    async fn empty_query_without_a_manifest_explains_what_to_select() {
        let crates = CrateRegistryPlugin::new();
        let items = crates
            .query(&query_ctx("crate", ""), &CancellationToken::new())
            .await;
        assert_eq!(items[0].title, "No Cargo.toml in the current context");
        let npm = NpmRegistryPlugin::new();
        let items = npm
            .query(&query_ctx("npm", "   "), &CancellationToken::new())
            .await;
        assert_eq!(items[0].title, "No package.json in the current context");
    }
}
