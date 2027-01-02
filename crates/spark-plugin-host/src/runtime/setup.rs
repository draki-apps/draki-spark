use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::Context;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use wasmtime::component::{HasSelf, Linker};
use wasmtime::{Engine, StoreLimits, StoreLimitsBuilder};

use crate::manifest::validate::MAX_PLUGIN_MEMORY_MB;
use crate::permissions::{is_blocked_ip, is_localhost_domain};

use super::{SparkPlugin, StoreState};

pub(super) const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_millis(2_000);
pub(super) const HTTP_READ_TIMEOUT: Duration = Duration::from_millis(4_000);
pub(super) const HTTP_TOTAL_TIMEOUT: Duration = Duration::from_millis(4_000);

struct SsrfSafeDnsResolver {
    allow_localhost: bool,
}

impl Resolve for SsrfSafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let allow_localhost = self.allow_localhost;
        Box::pin(async move {
            let resolved: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            let validated = if allow_localhost && is_localhost_domain(&host) {
                validate_localhost_addrs(resolved)?
            } else {
                validate_resolved_addrs(resolved)?
            };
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

pub(super) fn validate_localhost_addrs(
    addrs: Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, std::io::Error> {
    if addrs.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AddrNotAvailable,
            "dns resolution returned no addresses",
        ));
    }
    if addrs.iter().any(|addr| !is_loopback_ip(addr.ip())) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "blocked ssrf address",
        ));
    }
    Ok(addrs)
}

fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .is_some_and(|mapped| mapped.is_loopback())
        }
    }
}

pub(super) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    text.chars().take(max_chars).collect()
}

pub(super) fn memory_limit_bytes(max_memory_mb: u64) -> usize {
    let mb = if max_memory_mb == 0 {
        64
    } else {
        max_memory_mb.min(MAX_PLUGIN_MEMORY_MB)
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
    config.parallel_compilation(true);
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
    build_http_client(false)
}

pub(super) fn build_loopback_http() -> anyhow::Result<reqwest::Client> {
    build_http_client(true)
}

fn build_http_client(allow_localhost: bool) -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .dns_resolver(Arc::new(SsrfSafeDnsResolver { allow_localhost }))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(HTTP_CONNECT_TIMEOUT)
        .read_timeout(HTTP_READ_TIMEOUT)
        .timeout(HTTP_TOTAL_TIMEOUT)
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

/// Acquires `mutex`, recovering the inner value rather than cascading panics if a prior caller
/// panicked while holding the lock.
pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    #[test]
    fn dns_rebinding_validator_rejects_any_private_or_special_ip() {
        assert!(validate_resolved_addrs(Vec::new()).is_err());
        assert!(validate_localhost_addrs(Vec::new()).is_err());
        let public = vec![
            "1.1.1.1:443".parse().unwrap(),
            "8.8.8.8:443".parse().unwrap(),
        ];
        assert_eq!(validate_resolved_addrs(public.clone()).unwrap(), public);
        assert!(validate_localhost_addrs(public).is_err());

        for rebind in [
            "127.0.0.1:443",
            "169.254.169.254:80",
            "100.64.0.1:443",
            "224.0.0.1:443",
            "[::1]:443",
            "[ff02::1]:443",
            "[64:ff9b::1.1.1.1]:443",
            "[2002:a9fe:a9fe::1]:443",
        ] {
            let mixed = vec!["1.1.1.1:443".parse().unwrap(), rebind.parse().unwrap()];
            let err = validate_resolved_addrs(mixed).unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{rebind}");
            assert!(err.to_string().contains("blocked ssrf"), "{err}");
        }
    }

    #[tokio::test]
    async fn custom_dns_resolver_blocks_localhost_unless_explicitly_opted_in() {
        let err = match (SsrfSafeDnsResolver {
            allow_localhost: false,
        })
        .resolve(Name::from_str("localhost").unwrap())
        .await
        {
            Ok(_) => panic!("expected default DNS resolver to block localhost"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("blocked ssrf"), "{err}");

        let resolved: Vec<SocketAddr> = (SsrfSafeDnsResolver {
            allow_localhost: true,
        })
        .resolve(Name::from_str("localhost").unwrap())
        .await
        .expect("loopback DNS resolver permits localhost")
        .collect();
        assert!(!resolved.is_empty());
        assert!(resolved.iter().all(|addr| is_loopback_ip(addr.ip())));
    }
}
