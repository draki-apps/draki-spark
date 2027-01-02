use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use draki_plugin_updater::{
    UpdateCheckResult, UpdateInstaller, UpdateTransport, UpdaterConfig, UpdaterEngine,
    UpdaterError, UpdaterPlugin,
};
use draki_runtime::AppHandle;
use semver::Version;
use url::{Host, Url};

use super::differential::{DifferentialContext, install_update_with_updater_plus};
use super::package::{LaunchRequest, SparkPackageInstaller};
use super::state::{HubListener, PendingUpdate, SparkUpdateState, UpdateHub, pending_or_check};
use super::transport::{ReqwestUpdateTransport, current_manifest_platform, default_manifest_url};

/// Configuration for [`SparkUpdater::with_settings`].
pub struct SparkUpdaterSettings {
    pub manifest_url: String,
    pub current_version: String,
    pub allow_insecure_http: bool,
    pub installer: SparkPackageInstaller,
    pub baseline: Option<Vec<u8>>,
    pub app_handle: Option<AppHandle>,
    pub verifying_key: Option<[u8; 32]>,
}

impl SparkUpdaterSettings {
    /// HTTPS-only updater that launches a real installer from the cache directory.
    pub fn production(manifest_url: impl Into<String>) -> Self {
        Self {
            manifest_url: manifest_url.into(),
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            allow_insecure_http: false,
            installer: SparkPackageInstaller::system(),
            baseline: None,
            app_handle: None,
            verifying_key: compile_time_verifying_key(),
        }
    }

    /// Loopback-friendly updater that writes into `install_dir` and does not launch.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn insecure_dry_run(
        manifest_url: impl Into<String>,
        install_dir: impl Into<PathBuf>,
        baseline: Option<Vec<u8>>,
    ) -> Self {
        Self {
            manifest_url: manifest_url.into(),
            current_version: env!("CARGO_PKG_VERSION").to_owned(),
            allow_insecure_http: true,
            installer: SparkPackageInstaller::dry_run(install_dir),
            baseline,
            app_handle: None,
            verifying_key: None,
        }
    }

    /// Overrides the running Spark version reported during manifest comparison
    /// and baseline cache lookup.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn with_current_version(mut self, version: impl Into<String>) -> Self {
        self.current_version = version.into();
        self
    }
}

/// Spark facade over [`UpdaterEngine`] and `updater-plus` `0.8.1`.
pub struct SparkUpdater {
    engine: Arc<UpdaterEngine>,
    hub: Arc<UpdateHub>,
    transport: Arc<ReqwestUpdateTransport>,
    installer: Arc<SparkPackageInstaller>,
    endpoint: Url,
    current_version: Version,
    allow_loopback_http: bool,
    verifying_key: Option<[u8; 32]>,
}

impl SparkUpdater {
    /// Updater for an explicit manifest URL. The default release URL is
    /// [`default_manifest_url`].
    pub fn new(manifest_url: impl Into<String>) -> Result<Self, UpdaterError> {
        Self::with_settings(SparkUpdaterSettings::production(manifest_url))
    }

    /// Updater pointed at [`default_manifest_url`].
    pub fn with_default_manifest() -> Result<Self, UpdaterError> {
        Self::new(default_manifest_url())
    }

    pub fn with_settings(settings: SparkUpdaterSettings) -> Result<Self, UpdaterError> {
        let parsed_manifest = Url::parse(&settings.manifest_url)
            .map_err(|err| UpdaterError::Transport(format!("invalid manifest URL: {err}")))?;
        release_url_allowed(&parsed_manifest, settings.allow_insecure_http)
            .map_err(UpdaterError::Transport)?;

        let platform_key = current_manifest_platform().to_owned();
        let allow_loopback_http = cfg!(test) && settings.allow_insecure_http;
        let mut config = UpdaterConfig::new(&settings.current_version, &settings.manifest_url)?
            .with_platform_key(&platform_key)
            .allow_insecure_http(allow_loopback_http);
        if let Some(key) = settings.verifying_key {
            config = config.with_verifying_key(key);
        }
        config.validate()?;
        let current_semver = config.current_version().clone();
        settings.installer.cleanup_startup_staging();
        let transport = Arc::new(ReqwestUpdateTransport::with_https_only(
            &settings.current_version,
            !allow_loopback_http,
        )?);
        let baseline_cache = settings.installer.baseline_cache().ok();
        let hub = Arc::new(UpdateHub::new(
            settings.app_handle,
            settings.current_version,
            platform_key,
            baseline_cache,
        ));
        if let Some(baseline) = settings.baseline {
            *lock_mutex(&hub.baseline_override) = Some(baseline);
        }
        let installer = Arc::new(settings.installer);
        let engine = Arc::new(UpdaterEngine::new(
            config,
            Arc::clone(&transport) as Arc<dyn UpdateTransport>,
            Arc::clone(&installer) as Arc<dyn UpdateInstaller>,
            Arc::new(HubListener {
                hub: Arc::clone(&hub),
            }),
        ));
        Ok(Self {
            engine,
            hub,
            transport,
            installer,
            endpoint: parsed_manifest,
            current_version: current_semver,
            allow_loopback_http,
            verifying_key: settings.verifying_key,
        })
    }

    /// Plugin registered from `main` so boot can attach the host [`AppHandle`].
    pub fn plugin(&self) -> UpdaterPlugin {
        UpdaterPlugin::new(Arc::clone(&self.engine))
    }

    pub fn snapshot(&self) -> SparkUpdateState {
        self.hub.snapshot()
    }

    /// Remembers `handle` for `spark-updater` / `state-changed` events.
    pub fn attach_app_handle(&self, handle: AppHandle) {
        *lock_mutex(&self.hub.app_handle) = Some(handle);
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn recorded_launches(&self) -> Vec<LaunchRequest> {
        self.installer.launches()
    }

    pub async fn check_for_updates(&self) -> SparkUpdateState {
        let engine = Arc::clone(&self.engine);
        let hub = Arc::clone(&self.hub);
        let joined = tokio::task::spawn_blocking(move || match engine.check_for_update() {
            Ok(UpdateCheckResult::UpToDate { .. }) => hub.mark_up_to_date(),
            Ok(UpdateCheckResult::Available(_)) | Err(_) => {}
        })
        .await;
        if joined.is_err() {
            self.hub.publish(|state| {
                state.status = "error".to_owned();
                state.message = "updater task stopped".to_owned();
            });
        }
        self.snapshot()
    }

    /// Downloads the newest manifest entry, preferring a `updater-plus` `0.8.1`
    /// differential patch against the cached baseline package when a blockmap
    /// is published.
    pub async fn download_and_install_latest(&self) -> SparkUpdateState {
        let engine = Arc::clone(&self.engine);
        let hub = Arc::clone(&self.hub);
        let transport = Arc::clone(&self.transport);
        let installer = Arc::clone(&self.installer);
        let endpoint = self.endpoint.clone();
        let current_version = self.current_version.clone();
        let allow_loopback_http = self.allow_loopback_http;
        let verifying_key = self.verifying_key;

        let joined = tokio::task::spawn_blocking(move || {
            let PendingUpdate::Ready(update) = pending_or_check(&engine, &hub) else {
                return;
            };
            let had_blockmap = update.release.blockmap_url.is_some();
            let baseline = if had_blockmap {
                hub.baseline_bytes()
            } else {
                None
            };
            let had_baseline = baseline.is_some();
            let listener = HubListener {
                hub: Arc::clone(&hub),
            };
            let ctx = DifferentialContext {
                endpoint: &endpoint,
                current_version: &current_version,
                allow_insecure_http: allow_loopback_http,
                verifying_key,
                transport: &transport,
                installer: installer.as_ref(),
                listener: &listener,
            };
            if let Ok(summary) =
                install_update_with_updater_plus(&ctx, &update, baseline.as_deref())
            {
                hub.note_install_summary(&summary, had_blockmap, had_baseline);
            }
        })
        .await;
        if joined.is_err() {
            self.hub.publish(|state| {
                state.status = "error".to_owned();
                state.message = "updater task stopped".to_owned();
            });
        }
        self.snapshot()
    }
}

#[derive(Debug)]
pub(in crate::updater) struct RejectedReleaseUrl(pub(in crate::updater) String);
impl std::fmt::Display for RejectedReleaseUrl {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}
impl std::error::Error for RejectedReleaseUrl {}

pub(in crate::updater) fn compile_time_verifying_key() -> Option<[u8; 32]> {
    option_env!("SPARK_UPDATER_VERIFYING_KEY").and_then(parse_ed25519_verifying_key_hex)
}

pub(in crate::updater) fn parse_ed25519_verifying_key_hex(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(key)
}

pub(in crate::updater) fn trusted_release_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    host == "github.com"
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
}

pub(in crate::updater) fn is_loopback_url_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(domain)) => domain
            .trim_end_matches('.')
            .eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

/// Enforces `https://` onto trusted GitHub release hosts for all remote update
/// URLs. Plaintext `http://` is permitted strictly for loopback addresses
/// (`127.0.0.1`, `localhost`, `[::1]`) during unit tests.
pub(in crate::updater) fn release_url_allowed(
    url: &Url,
    allow_insecure_http: bool,
) -> Result<(), String> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!(
            "refusing update URL with embedded credentials: {url}"
        ));
    }
    let Some(host) = url.host_str() else {
        return Err(format!("refusing URL without a host: {url}"));
    };
    let loopback_test_ok = cfg!(test) && allow_insecure_http && is_loopback_url_host(url);
    match url.scheme() {
        "https" => {
            if trusted_release_host(host) || loopback_test_ok {
                Ok(())
            } else {
                Err(format!("refusing untrusted update host {host}"))
            }
        }
        "http" if loopback_test_ok => Ok(()),
        "http" => Err(format!("refusing insecure URL {url}; HTTPS is required")),
        other => Err(format!("refusing unsupported URL scheme {other}")),
    }
}

pub(in crate::updater) fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
