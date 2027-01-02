//! Short-TTL plugin KV cache for package registry version metadata.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use spark_plugin_guest::HostApi;

use super::manifest::RegistryKind;

/// 5-minute TTL keeps dependency audits instantaneous across keystrokes and updates
/// without serving stale registry versions for long.
pub(crate) const CACHE_TTL_MS: u64 = 5 * 60 * 1_000;
const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedVersion {
    version: String,
    fetched_at_ms: u64,
}

pub(crate) struct RegistryCache {
    kind: RegistryKind,
    entries: BTreeMap<String, CachedVersion>,
    dirty: bool,
}

impl RegistryCache {
    pub fn load(host: &impl HostApi, kind: RegistryKind) -> Self {
        let key = kv_key(kind);
        let entries = host
            .kv_get(key)
            .and_then(|raw| serde_json::from_str::<BTreeMap<String, CachedVersion>>(&raw).ok())
            .unwrap_or_default();
        Self {
            kind,
            entries,
            dirty: false,
        }
    }

    pub fn get_fresh(&self, package_name: &str, now_ms: u64) -> Option<String> {
        let entry = self.entries.get(package_name)?;
        if is_fresh(entry.fetched_at_ms, now_ms) && !entry.version.is_empty() {
            Some(entry.version.clone())
        } else {
            None
        }
    }

    pub fn insert(&mut self, package_name: &str, version: &str, now_ms: u64) {
        let trimmed = version.trim();
        if package_name.is_empty() || trimmed.is_empty() {
            return;
        }
        self.entries.insert(
            package_name.to_owned(),
            CachedVersion {
                version: trimmed.to_owned(),
                fetched_at_ms: now_ms,
            },
        );
        self.dirty = true;
    }

    pub fn flush(&mut self, host: &impl HostApi, now_ms: u64) {
        if !self.dirty {
            return;
        }
        self.entries
            .retain(|_, entry| is_fresh(entry.fetched_at_ms, now_ms));
        while self.entries.len() > MAX_CACHE_ENTRIES {
            let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.fetched_at_ms)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest_key);
        }
        if let Ok(encoded) = serde_json::to_string(&self.entries) {
            let _ = host.kv_set(kv_key(self.kind), &encoded);
        }
        self.dirty = false;
    }
}

fn kv_key(kind: RegistryKind) -> &'static str {
    match kind {
        RegistryKind::Crates => "pkg-registry:latest:v1:crates",
        RegistryKind::Npm => "pkg-registry:latest:v1:npm",
    }
}

fn is_fresh(fetched_at_ms: u64, now_ms: u64) -> bool {
    now_ms >= fetched_at_ms && now_ms.saturating_sub(fetched_at_ms) <= CACHE_TTL_MS
}
