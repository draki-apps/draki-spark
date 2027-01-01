use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Context;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use wasmtime::component::{HasSelf, Linker};
use wasmtime::{Engine, StoreLimits, StoreLimitsBuilder};

use crate::manifest::PluginManifest;
use crate::permissions::is_blocked_ip;

use super::{SparkPlugin, StoreState};

struct SsrfSafeDnsResolver;

impl Resolve for SsrfSafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let resolved: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let validated = validate_resolved_addrs(resolved)?;
            let iter: Addrs = Box::new(validated.into_iter());
            Ok(iter)
        })
    }
}

pub(super) fn validate_resolved_addrs(
    addrs: Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, std::io::Error> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "dns resolution returned no addresses",
        ));
    }
    if addrs.iter().any(|addr| is_blocked_ip(addr.ip())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "blocked ssrf address",
        ));
    }
    Ok(addrs)
}

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}

pub(super) fn trigger_matches(manifest: &PluginManifest, trigger: Option<&str>) -> bool {
    match trigger {
        None => manifest.global,
        Some(trigger) => {
            let trigger = trigger.trim();
            !trigger.is_empty()
                && (manifest.trigger.eq_ignore_ascii_case(trigger)
                    || manifest.id.eq_ignore_ascii_case(trigger)
                    || manifest
                        .aliases
                        .iter()
                        .any(|alias| alias.trim().eq_ignore_ascii_case(trigger)))
        }
    }
}

pub(super) fn memory_limit_bytes(max_memory_mb: u64) -> usize {
    let mb = if max_memory_mb == 0 {
        64
    } else {
        max_memory_mb
    };
    usize::try_from(mb.saturating_mul(1024 * 1024)).unwrap_or(usize::MAX)
}

pub(super) fn store_limits(memory_bytes: usize) -> StoreLimits {
    // `instances(2)` cannot instantiate a wasip2 component (`instance count too high at 3`).
    // Three is the smallest cap that still loads this component model.
    StoreLimitsBuilder::new()
        .memory_size(memory_bytes)
        .instances(3)
        .tables(16)
        .build()
}

pub(super) fn empty_wasi() -> wasmtime_wasi::WasiCtx {
    let mut builder = wasmtime_wasi::WasiCtxBuilder::new();
    builder.allow_tcp(false);
    builder.allow_udp(false);
    builder.allow_ip_name_lookup(false);
    builder.build()
}

pub(super) fn build_engine(cache_dir: &Path) -> anyhow::Result<Engine> {
    let mut cache_config = wasmtime::CacheConfig::new();
    cache_config.with_directory(cache_dir);
    let cache = wt(wasmtime::Cache::new(cache_config)).context("create wasmtime disk cache")?;
    let mut config = wasmtime::Config::new();
    enable_async(&mut config);
    config.wasm_component_model(true);
    config.epoch_interruption(true);
    config.cache(Some(cache));
    wt(Engine::new(&config)).context("create wasmtime engine")
}

#[allow(deprecated)]
pub(super) fn enable_async(config: &mut wasmtime::Config) {
    // Wasmtime 52 deprecates this switch because async entry points are always available.
    // Spark still sets it so every store can yield on the epoch deadline.
    config.async_support(true);
}

pub(super) fn host_state(state: &mut StoreState) -> &mut StoreState {
    state
}

pub(super) fn build_linker(engine: &Engine) -> anyhow::Result<Linker<StoreState>> {
    let mut linker = Linker::new(engine);
    wt(wasmtime_wasi::p2::add_to_linker_async(&mut linker))?;
    wt(SparkPlugin::add_to_linker::<StoreState, HasSelf<StoreState>>(&mut linker, host_state))?;
    Ok(linker)
}

pub(super) fn current_os() -> &'static str {
    if let Some(os) = spark_core::bdd_fixture::active().and_then(|fixture| fixture.host_os()) {
        return os;
    }
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

pub(crate) fn effective_home_dir() -> Option<PathBuf> {
    spark_core::bdd_fixture::active()
        .and_then(|fixture| fixture.home_dir())
        .or_else(dirs::home_dir)
}

pub(super) fn wt<T>(result: wasmtime::Result<T>) -> anyhow::Result<T> {
    result.map_err(|err| anyhow::anyhow!("{err:#}"))
}

pub(super) fn build_http() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(SsrfSafeDnsResolver))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(Duration::from_millis(4_000))
        .connect_timeout(Duration::from_millis(2_000))
        .build()
        .context("build plugin http client")
}

pub(super) fn prepare_dir(path: PathBuf) -> anyhow::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        anyhow::bail!("directory path is empty");
    }
    let expanded = expand_tilde(&path);
    let absolute = std::path::absolute(&expanded)
        .with_context(|| format!("resolve {}", expanded.display()))?;
    std::fs::create_dir_all(&absolute).with_context(|| format!("create {}", absolute.display()))?;
    Ok(absolute)
}

pub(super) fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        return effective_home_dir().unwrap_or_else(|| path.to_path_buf());
    }
    if let Some(rest) = text.strip_prefix("~/")
        && let Some(home) = effective_home_dir()
    {
        return home.join(rest);
    }
    path.to_path_buf()
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("wasm plugin host mutex poisoned")
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    #[test]
    fn dns_rebinding_validator_rejects_any_private_or_special_ip() {
        assert!(validate_resolved_addrs(Vec::new()).is_err());
        let public = vec![
            "1.1.1.1:443".parse().unwrap(),
            "8.8.8.8:443".parse().unwrap(),
        ];
        assert_eq!(validate_resolved_addrs(public.clone()).unwrap(), public);

        for rebind in [
            "127.0.0.1:443",
            "169.254.169.254:80",
            "100.64.0.1:443",
            "224.0.0.1:443",
            "[::1]:443",
            "[ff02::1]:443",
            "[64:ff9b::1.1.1.1]:443",
        ] {
            let mixed = vec!["1.1.1.1:443".parse().unwrap(), rebind.parse().unwrap()];
            let err = validate_resolved_addrs(mixed).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{rebind}");
            assert!(err.to_string().contains("blocked ssrf"), "{err}");
        }
    }

    #[tokio::test]
    async fn custom_dns_resolver_blocks_localhost_before_connect() {
        let name = Name::from_str("localhost").unwrap();
        let err = match SsrfSafeDnsResolver.resolve(name).await {
            Ok(_) => panic!("expected localhost DNS resolution to be blocked"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("blocked ssrf"), "{err}");
    }
}
