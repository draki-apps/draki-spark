use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock};

use spark_cap_secrets::{SecretBytes, SecretStore};

use super::super::MessageFuture;
use super::{
    WebDavDraft, WebDavFeedback, WebDavFuture, WebDavView, effective_locale, install,
    load_theme_pref, set_theme_global,
};

const SYNC_NOTES_PAUSED_TAG: &str = "Quick Notes: paused";
const SYNC_NOTES_ON_PREFIX: &str = "__sync_notes_on__:";
const SYNC_NOTES_OFF_PREFIX: &str = "__sync_notes_off__:";

/// Injectable host secret backend so unit tests never invoke the real OS keychain.
pub trait HostSecretBackend: Send + Sync {
    fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool>;
    fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<String>>;
    fn set_secret(&self, service: &str, account: &str, value: &str) -> anyhow::Result<()>;
    fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()>;
}

/// Hermetic in-memory secret backend used in unit tests and headless test runs.
#[derive(Debug, Default)]
pub struct InMemoryHostSecretBackend {
    entries: Mutex<HashMap<(String, String), String>>,
}

impl InMemoryHostSecretBackend {
    pub fn new() -> Self {
        Self::default()
    }
    fn guard(&self) -> MutexGuard<'_, HashMap<(String, String), String>> {
        self.entries
            .lock()
            .expect("in-memory host secret backend mutex poisoned")
    }
}

impl HostSecretBackend for InMemoryHostSecretBackend {
    fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        Ok(self.guard().contains_key(&(service.into(), account.into())))
    }
    fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<String>> {
        Ok(self.guard().get(&(service.into(), account.into())).cloned())
    }
    fn set_secret(&self, service: &str, account: &str, value: &str) -> anyhow::Result<()> {
        self.guard()
            .insert((service.into(), account.into()), value.into());
        Ok(())
    }
    fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        self.guard().remove(&(service.into(), account.into()));
        Ok(())
    }
}

#[cfg(not(test))]
struct OsHostSecretBackend;

#[cfg(not(test))]
impl HostSecretBackend for OsHostSecretBackend {
    fn has_secret(&self, service: &str, account: &str) -> anyhow::Result<bool> {
        SecretStore::new().has_secret(service, account)
    }
    fn get_secret(&self, service: &str, account: &str) -> anyhow::Result<Option<String>> {
        let Some(bytes) = SecretStore::new().get_secret(service, account)? else {
            return Ok(None);
        };
        std::str::from_utf8(&bytes)
            .map(|val| Some(val.to_owned()))
            .map_err(|_| anyhow::anyhow!("stored secret is not valid UTF-8"))
    }
    fn set_secret(&self, service: &str, account: &str, value: &str) -> anyhow::Result<()> {
        let mut scratch = SecretBytes::new(value.as_bytes().to_vec());
        SecretStore::new().set_secret(service, account, scratch.as_mut_slice(), false)
    }
    fn delete_secret(&self, service: &str, account: &str) -> anyhow::Result<()> {
        SecretStore::new().delete_secret(service, account)
    }
}

fn hermetic_secret_backend() -> &'static InMemoryHostSecretBackend {
    static STORE: OnceLock<InMemoryHostSecretBackend> = OnceLock::new();
    STORE.get_or_init(InMemoryHostSecretBackend::new)
}

pub(in crate::runtime_bridge) fn active_secret_backend() -> &'static dyn HostSecretBackend {
    #[cfg(test)]
    {
        let _ = (SecretBytes::new(Vec::new()), SecretStore::unsupported());
        hermetic_secret_backend()
    }
    #[cfg(not(test))]
    {
        static OS_STORE: OsHostSecretBackend = OsHostSecretBackend;
        let fixture_has_secrets =
            spark_core::bdd_fixture::active().is_some_and(|fixture| fixture.has_secrets());
        if crate::session_mode::SessionPolicy::from_env().headless_test && !fixture_has_secrets {
            hermetic_secret_backend()
        } else {
            &OS_STORE
        }
    }
}

pub(in crate::runtime_bridge) fn resolve_service(service: &str) -> String {
    #[cfg(test)]
    {
        format!("{}::{service}", super::super::spark_config_dir().display())
    }
    #[cfg(not(test))]
    {
        service.to_string()
    }
}

struct HostWebDavSecrets<'a> {
    backend: &'a dyn HostSecretBackend,
    service: String,
}

impl HostWebDavSecrets<'_> {
    fn active() -> Self {
        Self {
            backend: active_secret_backend(),
            service: resolve_service(spark_core::webdav_sync::WEBDAV_SECRET_SERVICE),
        }
    }
}

impl spark_core::webdav_sync::WebDavSecretStore for HostWebDavSecrets<'_> {
    fn get_password(&self) -> anyhow::Result<Option<String>> {
        self.backend.get_secret(
            &self.service,
            spark_core::webdav_sync::WEBDAV_SECRET_ACCOUNT,
        )
    }
    fn set_password(&self, password: &str) -> anyhow::Result<()> {
        self.backend.set_secret(
            &self.service,
            spark_core::webdav_sync::WEBDAV_SECRET_ACCOUNT,
            password,
        )
    }
    fn delete_password(&self) -> anyhow::Result<()> {
        self.backend.delete_secret(
            &self.service,
            spark_core::webdav_sync::WEBDAV_SECRET_ACCOUNT,
        )
    }
}

pub(crate) fn load_webdav_config_with(
    dir: &Path,
    secrets: &dyn spark_core::webdav_sync::WebDavSecretStore,
) -> WebDavView {
    let exists = dir
        .join(spark_core::webdav_sync::WEBDAV_CONFIG_FILE)
        .exists();
    let mut config = spark_core::WebDavConfig::load_with_secrets(dir, secrets);
    if !exists && crate::session_mode::SessionPolicy::from_env().headless_test {
        config.allow_insecure_http = true;
    }
    view_from_config_in(dir, &config)
}

pub fn load_webdav_config() -> WebDavView {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    let secrets = HostWebDavSecrets::active();
    load_webdav_config_with(&super::super::spark_config_dir(), &secrets)
}

pub(crate) fn save_webdav_config_with(
    dir: &Path,
    draft: &WebDavDraft,
    secrets: &dyn spark_core::webdav_sync::WebDavSecretStore,
) -> anyhow::Result<WebDavView> {
    let mut config = spark_core::WebDavConfig::load_with_secrets(dir, secrets);
    let trimmed_url = draft.server_url.trim();
    if !trimmed_url.is_empty() {
        spark_core::webdav_sync::normalize_server_url_with_policy(
            trimmed_url,
            draft.allow_insecure_http,
        )?;
    }
    let (sync_notes_override, raw_remote) = parse_remote_path_and_notes_pref(&draft.remote_path);
    if let Some(sync_notes) = sync_notes_override {
        config.sync_notes = sync_notes;
    }
    config.server_url = trimmed_url.to_string();
    config.username = draft.username.trim().to_string();
    config.password = draft.password.clone();
    let remote = raw_remote.trim();
    config.remote_path = if remote.is_empty() {
        spark_core::webdav_sync::DEFAULT_REMOTE_PATH.to_string()
    } else {
        remote.to_string()
    };
    config.auto_sync = draft.auto_sync;
    config.allow_insecure_http = draft.allow_insecure_http;
    config.enabled = !config.server_url.is_empty();
    config.save_with_secrets(dir, secrets)?;
    Ok(view_from_config_in(dir, &config))
}

fn parse_remote_path_and_notes_pref(remote_path: &str) -> (Option<bool>, &str) {
    if let Some(rest) = remote_path.strip_prefix(SYNC_NOTES_ON_PREFIX) {
        (Some(true), rest)
    } else if let Some(rest) = remote_path.strip_prefix(SYNC_NOTES_OFF_PREFIX) {
        (Some(false), rest)
    } else {
        (None, remote_path)
    }
}

pub fn save_webdav_config(draft: &WebDavDraft) -> anyhow::Result<WebDavView> {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    let secrets = HostWebDavSecrets::active();
    save_webdav_config_with(&super::super::spark_config_dir(), draft, &secrets)
}

pub(crate) fn clear_webdav_config_with(
    dir: &Path,
    secrets: &dyn spark_core::webdav_sync::WebDavSecretStore,
) -> anyhow::Result<WebDavView> {
    let cleared = spark_core::WebDavConfig::clear_with_secrets(dir, secrets)?;
    Ok(view_from_config_in(dir, &cleared))
}

pub fn clear_webdav_config() -> anyhow::Result<WebDavView> {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    let secrets = HostWebDavSecrets::active();
    clear_webdav_config_with(&super::super::spark_config_dir(), &secrets)
}

pub fn webdav_test_async() -> WebDavFuture {
    run_webdav(false, |dir, secrets| {
        let config = spark_core::WebDavConfig::load_with_secrets(&dir, secrets);
        Ok(spark_core::WebDavClient::new(config)?
            .test_connection()?
            .message)
    })
}

pub fn webdav_push_async() -> WebDavFuture {
    run_webdav(false, |dir, secrets| {
        Ok(spark_core::webdav_sync::push_and_record_with_secrets(&dir, secrets)?.message)
    })
}

pub fn webdav_pull_async() -> WebDavFuture {
    run_webdav(true, |dir, secrets| {
        Ok(spark_core::webdav_sync::pull_and_record_with_secrets(&dir, secrets)?.message)
    })
}

fn reload_after_webdav_pull(runtime: &super::super::SparkRuntime) {
    runtime.hub.reload_from_disk(&runtime.engine);
    let dir = super::super::spark_config_dir();
    *super::super::lock_mutex(&runtime.hotkeys) =
        spark_core::HotkeySetupManager::load_or_default(&dir);
    *super::super::lock_mutex(&runtime.plugin_hotkeys) =
        spark_core::PluginHotkeyStore::load_or_default(&dir);
    let _ = set_theme_global(&load_theme_pref());
    let locale = effective_locale();
    spark_core::set_display_locale(&locale);
    super::super::emit_host_event("locale-changed", &locale);
    super::super::emit_host_config_changed();
}

pub fn reload_index_async() -> MessageFuture {
    let runtime = install();
    Box::pin(async move {
        let task = std::sync::Arc::clone(&runtime);
        if runtime
            .tokio
            .spawn_blocking(move || task.engine.reload_apps())
            .await
            .is_err()
        {
            return "Could not reload the application index".to_string();
        }
        super::super::emit_host_config_changed();
        "Application index reloaded".to_string()
    })
}

fn run_webdav(
    reload_on_ok: bool,
    operation: impl FnOnce(
        std::path::PathBuf,
        &dyn spark_core::webdav_sync::WebDavSecretStore,
    ) -> anyhow::Result<String>
    + Send
    + 'static,
) -> WebDavFuture {
    let runtime = install();
    Box::pin(async move {
        let joined = runtime.tokio.spawn_blocking(move || {
            let dir = super::super::spark_config_dir();
            let secrets = HostWebDavSecrets::active();
            let secret = spark_core::WebDavConfig::load_with_secrets(&dir, &secrets).password;
            match operation(dir, &secrets) {
                Ok(message) => (true, redact_secret(&message, &secret)),
                Err(err) => (false, redact_secret(&format!("{err:#}"), &secret)),
            }
        });
        let (ok, message) = joined
            .await
            .unwrap_or((false, "WebDAV task stopped".to_string()));
        if ok && reload_on_ok {
            reload_after_webdav_pull(&runtime);
        }
        WebDavFeedback {
            ok,
            message,
            config: load_webdav_config(),
        }
    })
}

fn view_from_config_in(dir: &Path, config: &spark_core::WebDavConfig) -> WebDavView {
    let (regular_notes, conflict_notes) = spark_core::notes::NotesStore::new(dir).note_counts();
    let state_conflicts =
        spark_core::webdav_sync::WebDavSyncState::load_or_default(dir).last_conflict_count;
    let total_notes = regular_notes + conflict_notes;
    let active_conflicts = conflict_notes.max(state_conflicts);

    let mut last_sync_label = config
        .last_sync_ms
        .map(format_unix_ms)
        .unwrap_or_else(|| "Never".to_string());
    if total_notes > 0 {
        let noun = if total_notes == 1 { "note" } else { "notes" };
        last_sync_label.push_str(&format!(" · {total_notes} {noun}"));
    }
    if active_conflicts > 0 {
        let noun = if active_conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        last_sync_label.push_str(&format!(" · {active_conflicts} {noun}"));
    }

    let base_status = config.last_sync_status.clone().unwrap_or_default();
    let last_sync_status = match (config.sync_notes, base_status.is_empty()) {
        (true, _) => base_status,
        (false, true) => SYNC_NOTES_PAUSED_TAG.to_string(),
        (false, false) if base_status.contains(SYNC_NOTES_PAUSED_TAG) => base_status,
        (false, false) => format!("{base_status} · {SYNC_NOTES_PAUSED_TAG}"),
    };

    WebDavView {
        server_url: config.server_url.clone(),
        username: config.username.clone(),
        password: String::new(),
        password_saved: !config.password.is_empty(),
        remote_path: config.remote_path.clone(),
        auto_sync: config.auto_sync,
        allow_insecure_http: config.allow_insecure_http,
        last_sync_status,
        last_sync_label,
    }
}

pub(super) fn redact_secret(message: &str, secret: &str) -> String {
    if secret.chars().count() < 3 {
        return message.to_string();
    }
    message.replace(secret, "[REDACTED]")
}

pub(super) fn format_unix_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, tod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400) as u64);
    let (hour, minute) = (tod / 3600, (tod % 3600) / 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let year_base = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year_base + 1 } else { year_base };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}
