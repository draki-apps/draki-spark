//! Short-TTL KV snapshot cache so typing filter characters does not re-spawn `docker`/`podman`.

use spark_plugin_guest::HostApi;

use crate::model::DockerView;

pub(crate) const CACHE_TTL_MS: u64 = 8_000;
const MAX_KV_VALUE_BYTES: usize = 60_000;
const CONTAINERS_CACHE_KEY: &str = "cache:containers:v1";
const IMAGES_CACHE_KEY: &str = "cache:images:v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CachedListing {
    pub cli: &'static str,
    pub stdout: String,
}

pub(crate) fn read_cached_listing(host: &impl HostApi, view: DockerView) -> Option<CachedListing> {
    let raw = host.kv_get(cache_key(view))?;
    if raw.is_empty() {
        return None;
    }
    let (header, stdout) = raw.split_once('\n')?;
    let (stamp_str, cli_raw) = header.split_once('\t')?;
    let fetched_at_ms = stamp_str.parse::<u64>().ok()?;
    let now_ms = host.now_unix_ms();
    if now_ms < fetched_at_ms || now_ms.saturating_sub(fetched_at_ms) > CACHE_TTL_MS {
        return None;
    }
    let cli = match cli_raw {
        "docker" => "docker",
        "podman" => "podman",
        _ => return None,
    };
    Some(CachedListing {
        cli,
        stdout: stdout.to_owned(),
    })
}

pub(crate) fn write_cached_listing(host: &impl HostApi, view: DockerView, cli: &str, stdout: &str) {
    let header = format!("{}\t{cli}\n", host.now_unix_ms());
    if header.len() >= MAX_KV_VALUE_BYTES {
        return;
    }
    let budget = MAX_KV_VALUE_BYTES - header.len();
    let body = cap_lines_utf8(stdout, budget);
    let mut payload = String::with_capacity(header.len() + body.len());
    payload.push_str(&header);
    payload.push_str(body);
    let _ = host.kv_set(cache_key(view), &payload);
}

pub(crate) fn invalidate_cache(host: &impl HostApi) {
    let _ = host.kv_set(CONTAINERS_CACHE_KEY, "");
    let _ = host.kv_set(IMAGES_CACHE_KEY, "");
}

fn cache_key(view: DockerView) -> &'static str {
    match view {
        DockerView::Containers => CONTAINERS_CACHE_KEY,
        DockerView::Images => IMAGES_CACHE_KEY,
    }
}

pub(crate) fn cap_lines_utf8(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    let Some(slice) = text.get(..end) else {
        return "";
    };
    match slice.rfind('\n') {
        Some(newline) => slice.get(..=newline).unwrap_or(slice),
        None => slice,
    }
}
