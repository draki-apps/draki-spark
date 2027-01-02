//! Short-TTL KV cache for `kubectl` resource snapshots, scoped to active context & namespace.

use serde::{Serialize, de::DeserializeOwned};
use spark_plugin_guest::HostApi;

use crate::model::{PodRecord, ServiceRecord};

pub(crate) const CACHE_TTL_MS: u64 = 8_000;
const MAX_KV_VALUE_BYTES: usize = 60_000;
const MAX_CACHED_ITEMS: usize = 300;
const NS_CACHE_KEY: &str = "cache:ns:v1";
const PODS_CACHE_KEY: &str = "cache:pods:v1";
const SVC_CACHE_KEY: &str = "cache:svc:v1";

#[derive(Serialize, serde::Deserialize)]
struct CacheEnvelope<T> {
    ts: u64,
    ctx: String,
    ns: String,
    items: Vec<T>,
}

pub(crate) fn read_cached_namespaces(host: &impl HostApi, context: &str) -> Option<Vec<String>> {
    read_scoped(host, NS_CACHE_KEY, context, "")
}

pub(crate) fn write_cached_namespaces(host: &impl HostApi, context: &str, items: &[String]) {
    write_scoped(host, NS_CACHE_KEY, context, "", items);
}

pub(crate) fn read_cached_pods(
    host: &impl HostApi,
    context: &str,
    namespace: &str,
) -> Option<Vec<PodRecord>> {
    read_scoped(host, PODS_CACHE_KEY, context, namespace)
}

pub(crate) fn write_cached_pods(
    host: &impl HostApi,
    context: &str,
    namespace: &str,
    items: &[PodRecord],
) {
    write_scoped(host, PODS_CACHE_KEY, context, namespace, items);
}

pub(crate) fn read_cached_services(
    host: &impl HostApi,
    context: &str,
    namespace: &str,
) -> Option<Vec<ServiceRecord>> {
    read_scoped(host, SVC_CACHE_KEY, context, namespace)
}

pub(crate) fn write_cached_services(
    host: &impl HostApi,
    context: &str,
    namespace: &str,
    items: &[ServiceRecord],
) {
    write_scoped(host, SVC_CACHE_KEY, context, namespace, items);
}

pub(crate) fn invalidate_cache(host: &impl HostApi) {
    let _ = host.kv_set(NS_CACHE_KEY, "");
    let _ = host.kv_set(PODS_CACHE_KEY, "");
    let _ = host.kv_set(SVC_CACHE_KEY, "");
}

fn read_scoped<T: DeserializeOwned>(
    host: &impl HostApi,
    key: &str,
    context: &str,
    namespace: &str,
) -> Option<Vec<T>> {
    let raw = host.kv_get(key)?;
    if raw.is_empty() {
        return None;
    }
    let envelope: CacheEnvelope<T> = serde_json::from_str(&raw).ok()?;
    if envelope.ctx != context || envelope.ns != namespace {
        return None;
    }
    let now_ms = host.now_unix_ms();
    if now_ms < envelope.ts || now_ms.saturating_sub(envelope.ts) > CACHE_TTL_MS {
        return None;
    }
    Some(envelope.items)
}

fn write_scoped<T: Serialize + Clone>(
    host: &impl HostApi,
    key: &str,
    context: &str,
    namespace: &str,
    items: &[T],
) {
    let ts = host.now_unix_ms();
    let mut cap = items.len().min(MAX_CACHED_ITEMS);
    loop {
        let envelope = CacheEnvelope {
            ts,
            ctx: context.to_owned(),
            ns: namespace.to_owned(),
            items: items[..cap].to_vec(),
        };
        if let Ok(encoded) = serde_json::to_string(&envelope)
            && encoded.len() <= MAX_KV_VALUE_BYTES
        {
            let _ = host.kv_set(key, &encoded);
            return;
        }
        if cap == 0 {
            return;
        }
        cap /= 2;
    }
}
