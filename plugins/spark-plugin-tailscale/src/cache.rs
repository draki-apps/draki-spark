//! Short-TTL KV cache for `tailscale status --json` peer snapshots.

use serde_json::{Value, json};
use spark_plugin_guest::HostApi;

use crate::parse::Peer;

pub const CACHE_TTL_MS: u64 = 8_000;
const PEERS_CACHE_KEY: &str = "cache:peers:v1";
const MAX_KV_VALUE_BYTES: usize = 60_000;
const MAX_CACHED_PEERS: usize = 250;

pub fn read_cached_peers(host: &impl HostApi) -> Option<Vec<Peer>> {
    let raw = host.kv_get(PEERS_CACHE_KEY)?;
    if raw.is_empty() {
        return None;
    }
    let root: Value = serde_json::from_str(&raw).ok()?;
    let fetched_at_ms = root.get("ts")?.as_u64()?;
    let now_ms = host.now_unix_ms();
    if now_ms < fetched_at_ms || now_ms.saturating_sub(fetched_at_ms) > CACHE_TTL_MS {
        return None;
    }
    let list = root.get("peers")?.as_array()?;
    let mut peers = Vec::with_capacity(list.len());
    for item in list {
        peers.push(Peer {
            hostname: item.get("h")?.as_str()?.to_owned(),
            dns_name: item.get("d")?.as_str()?.to_owned(),
            os: item.get("o")?.as_str()?.to_owned(),
            ipv4: item.get("v4")?.as_str()?.to_owned(),
            ipv6: item.get("v6")?.as_str()?.to_owned(),
            online: item.get("on")?.as_bool()?,
            exit_node: item.get("ex")?.as_bool()?,
            this_device: item.get("me")?.as_bool()?,
        });
    }
    Some(peers)
}

pub fn write_cached_peers(host: &impl HostApi, peers: &[Peer]) {
    let now_ms = host.now_unix_ms();
    let mut cap = peers.len().min(MAX_CACHED_PEERS);
    while cap > 0 {
        let encoded: Vec<Value> = peers[..cap]
            .iter()
            .map(|peer| {
                json!({
                    "h": peer.hostname,
                    "d": peer.dns_name,
                    "o": peer.os,
                    "v4": peer.ipv4,
                    "v6": peer.ipv6,
                    "on": peer.online,
                    "ex": peer.exit_node,
                    "me": peer.this_device,
                })
            })
            .collect();
        let payload = json!({
            "ts": now_ms,
            "peers": encoded,
        })
        .to_string();
        if payload.len() <= MAX_KV_VALUE_BYTES {
            let _ = host.kv_set(PEERS_CACHE_KEY, &payload);
            return;
        }
        cap /= 2;
    }
}

pub fn invalidate_cache(host: &impl HostApi) {
    let _ = host.kv_set(PEERS_CACHE_KEY, "");
}
