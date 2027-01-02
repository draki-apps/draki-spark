//! HTTP search and bounded, KV-cached manifest audit.

use spark_plugin_guest::{
    HostApi, HttpRequest, ResultItem, action_copy, action_exec, action_open_url,
};

use super::cache::RegistryCache;
use super::manifest::{RegistryKind, is_outdated, parse_manifest};
use super::query::{hint, row};

/// Strict per-query HTTP fan-out cap so synchronous WASI HTTP calls never stall on large manifests.
pub(crate) const MAX_AUDIT_HTTP_FANOUT: usize = 6;
const MAX_AUDIT_MANIFEST_DEPS: usize = 24;
const AUDIT_HTTP_TIMEOUT_MS: u32 = 2_500;

pub(super) fn search(
    host: &impl HostApi,
    kind: RegistryKind,
    query: &str,
) -> Result<Vec<ResultItem>, String> {
    let url = search_url(kind, query);
    let response = match host.http_fetch(&HttpRequest {
        method: "GET".into(),
        url,
        headers: Vec::new(),
        body: None,
        timeout_ms: Some(5_000),
    }) {
        Ok(response) => response,
        Err(_) => {
            return Ok(vec![hint(
                "Registry is offline",
                "Search again when the network is available",
            )]);
        }
    };
    if response.status < 200 || response.status >= 300 {
        return Ok(vec![hint(
            "Registry search failed",
            &format!("HTTP {}", response.status),
        )]);
    }
    let body = String::from_utf8_lossy(&response.body);
    let now_ms = host.now_unix_ms();
    let mut cache = RegistryCache::load(host, kind);
    let items = parse_search(kind, &body, &mut cache, now_ms)?;
    cache.flush(host, now_ms);
    Ok(items)
}

pub(super) fn audit_manifest(
    host: &impl HostApi,
    kind: RegistryKind,
) -> Result<Vec<ResultItem>, String> {
    let wanted = match kind {
        RegistryKind::Crates => "Cargo.toml",
        RegistryKind::Npm => "package.json",
    };
    let context = host.get_context()?;
    let mut paths = context.selected_files;
    if let Some(dir) = context.active_dir {
        paths.push(format!("{}/{}", dir.trim_end_matches('/'), wanted));
    }
    let Some(path) = paths
        .into_iter()
        .find(|path| path.rsplit(['/', '\\']).next() == Some(wanted))
    else {
        return Ok(vec![hint(
            &format!("No {wanted} in the active context"),
            "Select a manifest or open its directory",
        )]);
    };
    let bytes = host.fs_read_bytes(&path)?;
    let content = String::from_utf8_lossy(&bytes);
    let deps = parse_manifest(kind, &content);
    if deps.is_empty() {
        return Ok(vec![hint(
            &format!("{wanted} has no registry dependencies"),
            &path,
        )]);
    }

    let now_ms = host.now_unix_ms();
    let mut cache = RegistryCache::load(host, kind);
    let mut network_fetches = 0usize;
    let mut deferred_count = 0usize;
    let mut outdated = Vec::new();
    let mut items = Vec::new();

    for dep in deps.iter().take(MAX_AUDIT_MANIFEST_DEPS) {
        if host.is_canceled() {
            cache.flush(host, now_ms);
            return Err("cancelled".into());
        }
        let resolution = if let Some(cached) = cache.get_fresh(&dep.name, now_ms) {
            DepResolution::Resolved(cached)
        } else if network_fetches < MAX_AUDIT_HTTP_FANOUT {
            network_fetches += 1;
            match fetch_latest(host, kind, &dep.name) {
                Some(latest) => {
                    cache.insert(&dep.name, &latest, now_ms);
                    DepResolution::Resolved(latest)
                }
                None => DepResolution::Failed,
            }
        } else {
            deferred_count += 1;
            DepResolution::Deferred
        };

        let (latest_opt, stale, subtitle) = match resolution {
            DepResolution::Resolved(latest) => {
                let is_stale = is_outdated(&dep.version_req, &latest);
                let sub = if is_stale {
                    format!("{} → {latest} · {}", dep.version_req, dep.section)
                } else {
                    format!("{} (latest {latest})", dep.version_req)
                };
                (Some(latest), is_stale, sub)
            }
            DepResolution::Failed => (None, false, format!("{} · lookup failed", dep.version_req)),
            DepResolution::Deferred => (
                None,
                false,
                format!(
                    "{} · queued (capped at {MAX_AUDIT_HTTP_FANOUT} live lookups/query)",
                    dep.version_req
                ),
            ),
        };

        if stale && let Some(latest) = latest_opt.clone() {
            outdated.push((dep.name.clone(), latest));
        }
        let primary = if stale {
            let payload = serde_json::json!({
                "manifest": path,
                "updates": [{"name": dep.name, "version": latest_opt.unwrap_or_default()}]
            })
            .to_string();
            action_exec("update-dep", "Update", payload)
        } else if latest_opt.is_none() && deferred_count > 0 {
            action_exec("audit-more", "Audit Next Batch", "{}")
        } else {
            action_copy("copy", dep.version_req.clone())
        };
        let score = if stale { 1_600 } else { 1_400 };
        let mut dep_row = row(
            &format!("pkg:{}", dep.name),
            dep.name.clone(),
            &subtitle,
            Some(dep.section.clone()),
            score,
            primary,
        );
        dep_row.path = Some(path.clone());
        items.push(dep_row);
    }
    cache.flush(host, now_ms);

    if deferred_count > 0 {
        items.insert(
            0,
            row(
                "pkg:audit-more",
                format!("Audit {deferred_count} remaining dependencies"),
                &format!(
                    "Checked {MAX_AUDIT_HTTP_FANOUT} live + cached deps · Press ↩ to audit next batch"
                ),
                Some("Audit".into()),
                1_900,
                action_exec("audit-more", "Audit Next Batch", "{}"),
            ),
        );
    }
    if !outdated.is_empty() {
        let payload = serde_json::json!({
            "manifest": path,
            "updates": outdated
                .iter()
                .map(|(name, version)| serde_json::json!({"name": name, "version": version}))
                .collect::<Vec<_>>()
        })
        .to_string();
        items.insert(
            0,
            row(
                "pkg:update-all",
                format!("Update {} dependencies", outdated.len()),
                &path,
                Some("Update".into()),
                2_000,
                action_exec("update-all", "Update all", payload),
            ),
        );
    }
    Ok(items)
}

enum DepResolution {
    Resolved(String),
    Failed,
    Deferred,
}

fn fetch_latest(host: &impl HostApi, kind: RegistryKind, name: &str) -> Option<String> {
    let response = host
        .http_fetch(&HttpRequest {
            method: "GET".into(),
            url: latest_url(kind, name),
            headers: Vec::new(),
            body: None,
            timeout_ms: Some(AUDIT_HTTP_TIMEOUT_MS),
        })
        .ok()?;
    if response.status < 200 || response.status >= 300 {
        return None;
    }
    let body = String::from_utf8_lossy(&response.body);
    let value: serde_json::Value = serde_json::from_str(&body).ok()?;
    match kind {
        RegistryKind::Crates => ["max_stable_version", "max_version", "newest_version"]
            .iter()
            .find_map(|key| {
                value
                    .get("crate")
                    .and_then(|item| item.get(*key))
                    .or_else(|| value.get(*key))
                    .and_then(|item| item.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            }),
        RegistryKind::Npm => value
            .get("version")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
    }
}

fn parse_search(
    kind: RegistryKind,
    body: &str,
    cache: &mut RegistryCache,
    now_ms: u64,
) -> Result<Vec<ResultItem>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "invalid registry response".to_owned())?;
    let mut items = Vec::new();
    match kind {
        RegistryKind::Crates => {
            for (index, hit) in value
                .get("crates")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .take(8)
                .enumerate()
            {
                let Some(name) = hit.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let version = hit
                    .get("max_stable_version")
                    .or_else(|| hit.get("newest_version"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !version.is_empty() {
                    cache.insert(name, version, now_ms);
                }
                items.push(row(
                    &format!("crate:{name}"),
                    format!("{name} {version}"),
                    hit.get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                    Some("crates.io".into()),
                    1_500 - index as i64,
                    action_open_url("open", format!("https://crates.io/crates/{name}")),
                ));
            }
        }
        RegistryKind::Npm => {
            for (index, hit) in value
                .get("objects")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .take(8)
                .enumerate()
            {
                let Some(package) = hit.get("package") else {
                    continue;
                };
                let Some(name) = package.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let version = package
                    .get("version")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !version.is_empty() {
                    cache.insert(name, version, now_ms);
                }
                items.push(row(
                    &format!("npm:{name}"),
                    format!("{name} {version}"),
                    package
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                    Some("npm".into()),
                    1_500 - index as i64,
                    action_open_url("open", format!("https://www.npmjs.com/package/{name}")),
                ));
            }
        }
    }
    if items.is_empty() {
        items.push(hint("No packages found", "Try a different name"));
    }
    Ok(items)
}

fn search_url(kind: RegistryKind, query: &str) -> String {
    let query = url_encode(query);
    match kind {
        RegistryKind::Crates => format!("https://crates.io/api/v1/crates?q={query}&per_page=8"),
        RegistryKind::Npm => format!("https://registry.npmjs.org/-/v1/search?text={query}&size=8"),
    }
}

fn latest_url(kind: RegistryKind, name: &str) -> String {
    let name = url_encode(name);
    match kind {
        RegistryKind::Crates => format!("https://crates.io/api/v1/crates/{name}"),
        RegistryKind::Npm => format!("https://registry.npmjs.org/{name}/latest"),
    }
}

fn url_encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}
