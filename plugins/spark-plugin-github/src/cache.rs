use serde::{Deserialize, Serialize};
use spark_plugin_guest::{HostApi, ResultItem, fuzzy_score};

use crate::MAX_RESULTS;
use crate::items::hit_to_result_item;

pub(crate) const CACHE_KEY: &str = "github_cache_v1";
pub(crate) const CACHE_TTL_MS: u64 = 60_000;
const MAX_CACHE_ENTRIES: usize = 8;
pub(crate) const MAX_CACHED_HITS: usize = 12;
const MAX_KV_PAYLOAD_BYTES: usize = 48_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HitKind {
    Repo,
    Issue,
    Pr,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CachedHit {
    pub kind: HitKind,
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: Option<String>,
    pub preview: Option<String>,
    pub url: String,
    pub clone_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheEntry {
    scope: String,
    query: String,
    fetched_ms: u64,
    hits: Vec<CachedHit>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct CacheStore {
    entries: Vec<CacheEntry>,
}

pub(crate) fn normalize_cache_query(query: &str) -> String {
    query
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub(crate) fn is_fresh(fetched_ms: u64, now_ms: u64) -> bool {
    now_ms >= fetched_ms && now_ms.saturating_sub(fetched_ms) < CACHE_TTL_MS
}

pub(crate) fn lookup_cached(
    host: &impl HostApi,
    scope: &str,
    raw_query: &str,
) -> Option<Vec<ResultItem>> {
    let normalized = normalize_cache_query(raw_query);
    if normalized.is_empty() {
        return None;
    }
    let raw_store = host.kv_get(CACHE_KEY)?;
    let store: CacheStore = serde_json::from_str(&raw_store).ok()?;
    let now_ms = host.now_unix_ms();

    if let Some(exact) = store.entries.iter().find(|entry| {
        entry.scope == scope && entry.query == normalized && is_fresh(entry.fetched_ms, now_ms)
    }) {
        return Some(
            exact
                .hits
                .iter()
                .take(MAX_RESULTS)
                .enumerate()
                .map(|(index, hit)| {
                    let base = if matches!(hit.kind, HitKind::Repo) {
                        2_000
                    } else {
                        1_900
                    };
                    let offset = i64::try_from(index).unwrap_or(0);
                    hit_to_result_item(hit, base - offset)
                })
                .collect(),
        );
    }

    let prefix_entry = store
        .entries
        .iter()
        .filter(|entry| {
            entry.scope == scope
                && is_fresh(entry.fetched_ms, now_ms)
                && entry.query.chars().count() >= 3
                && normalized.starts_with(&entry.query)
        })
        .max_by_key(|entry| entry.query.len())?;

    let mut filtered: Vec<(i64, ResultItem)> = prefix_entry
        .hits
        .iter()
        .filter_map(|hit| {
            let preview = hit.preview.as_deref().unwrap_or("");
            let badge = hit.badge.as_deref().unwrap_or("");
            let matched = fuzzy_score(raw_query, &[&hit.title, &hit.subtitle, preview, badge])?;
            let score = 1_900 + matched.min(500);
            Some((score, hit_to_result_item(hit, score)))
        })
        .collect();

    if filtered.is_empty() {
        return None;
    }
    filtered.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.title.cmp(&right.1.title))
    });
    Some(
        filtered
            .into_iter()
            .take(MAX_RESULTS)
            .map(|(_, item)| item)
            .collect(),
    )
}

pub(crate) fn store_cached(
    host: &impl HostApi,
    scope: &str,
    raw_query: &str,
    mut hits: Vec<CachedHit>,
) {
    let normalized = normalize_cache_query(raw_query);
    if normalized.is_empty() {
        return;
    }
    hits.truncate(MAX_CACHED_HITS);
    let now_ms = host.now_unix_ms();
    let mut store: CacheStore = host
        .kv_get(CACHE_KEY)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();

    store.entries.retain(|entry| {
        is_fresh(entry.fetched_ms, now_ms) && (entry.scope != scope || entry.query != normalized)
    });
    store.entries.insert(
        0,
        CacheEntry {
            scope: scope.to_string(),
            query: normalized,
            fetched_ms: now_ms,
            hits,
        },
    );
    store.entries.truncate(MAX_CACHE_ENTRIES);

    while !store.entries.is_empty() {
        let Ok(serialized) = serde_json::to_string(&store) else {
            return;
        };
        if serialized.len() <= MAX_KV_PAYLOAD_BYTES {
            let _ = host.kv_set(CACHE_KEY, &serialized);
            return;
        }
        store.entries.pop();
    }
}

pub(crate) fn clear_cache(host: &impl HostApi) -> Result<(), String> {
    host.kv_set(CACHE_KEY, "{\"entries\":[]}")
}

/// Scrubs GitHub PATs (`ghp_`, `gho_`, `ghu_`, `ghs_`, `ghr_`, `github_pat_`),
/// `Bearer`/`token` credentials, and the active KV token from any text.
pub(crate) fn redact_secrets(input: &str, active_token: Option<&str>) -> String {
    let mut scrubbed = input.to_string();
    if let Some(secret) = active_token.map(str::trim).filter(|s| !s.is_empty()) {
        scrubbed = scrubbed.replace(secret, "[REDACTED]");
    }
    let prefixes = ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"];
    for prefix in prefixes {
        scrubbed = redact_prefixed_token(&scrubbed, prefix);
    }
    for scheme in ["Bearer ", "bearer ", "token ", "Token "] {
        scrubbed = redact_auth_scheme(&scrubbed, scheme);
    }
    scrubbed
}

fn redact_prefixed_token(input: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(prefix) {
        out.push_str(&rest[..pos]);
        out.push_str("[REDACTED]");
        let after = &rest[pos + prefix.len()..];
        let token_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        rest = &after[token_len..];
    }
    out.push_str(rest);
    out
}

fn redact_auth_scheme(input: &str, scheme: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(scheme) {
        out.push_str(&rest[..pos]);
        out.push_str(scheme);
        let after = &rest[pos + scheme.len()..];
        if let Some(stripped) = after.strip_prefix("[REDACTED]") {
            out.push_str("[REDACTED]");
            rest = stripped;
            continue;
        }
        let secret_len = after
            .bytes()
            .take_while(|b| !b.is_ascii_whitespace() && !matches!(*b, b'"' | b'\'' | b',' | b')'))
            .count();
        if secret_len > 0 {
            out.push_str("[REDACTED]");
            rest = &after[secret_len..];
        } else {
            rest = after;
        }
    }
    out.push_str(rest);
    out
}
