use super::super::MessageFuture;
use super::{
    WebDavDraft, WebDavFeedback, WebDavFuture, WebDavView, effective_locale, install,
    load_theme_pref, set_theme_global,
};

pub fn load_webdav_config() -> WebDavView {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    view_from_config(&spark_core::WebDavConfig::load_or_default(
        &super::super::spark_config_dir(),
    ))
}
pub fn save_webdav_config(draft: &WebDavDraft) -> anyhow::Result<WebDavView> {
    #[cfg(test)]
    super::super::isolate_test_runtime_dirs();
    let dir = super::super::spark_config_dir();
    let mut config = spark_core::WebDavConfig::load_or_default(&dir);
    config.server_url = draft.server_url.trim().to_string();
    config.username = draft.username.trim().to_string();
    config.password = draft.password.clone();
    let remote = draft.remote_path.trim();
    config.remote_path = if remote.is_empty() {
        spark_core::webdav_sync::DEFAULT_REMOTE_PATH.to_string()
    } else {
        remote.to_string()
    };
    config.auto_sync = draft.auto_sync;
    config.enabled = !config.server_url.is_empty();
    config.save(&dir)?;
    Ok(view_from_config(&config))
}
pub fn webdav_test_async() -> WebDavFuture {
    run_webdav(|dir| {
        let config = spark_core::WebDavConfig::load_or_default(&dir);
        let secret = config.password.clone();
        let client = spark_core::WebDavClient::new(config)?;
        let report = client.test_connection()?;
        Ok(redact_secret(&report.message, &secret))
    })
}
pub fn webdav_push_async() -> WebDavFuture {
    run_webdav(|dir| {
        let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
        let outcome = spark_core::push_and_record(&dir)?;
        Ok(redact_secret(&outcome.message, &secret))
    })
}
pub fn webdav_pull_async() -> WebDavFuture {
    let runtime = install();
    Box::pin(async move {
        let joined = runtime.tokio.spawn_blocking(|| {
            let dir = super::super::spark_config_dir();
            let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
            match spark_core::pull_and_record(&dir) {
                Ok(outcome) => (true, redact_secret(&outcome.message, &secret)),
                Err(err) => (false, redact_secret(&format!("{err:#}"), &secret)),
            }
        });
        let (ok, message) = joined
            .await
            .unwrap_or((false, "WebDAV task stopped".to_string()));
        if ok {
            reload_after_webdav_pull(&runtime);
        }
        WebDavFeedback {
            ok,
            message,
            config: load_webdav_config(),
        }
    })
}
fn reload_after_webdav_pull(runtime: &super::super::SparkRuntime) {
    runtime.hub.reload_from_disk(&runtime.engine);
    let dir = super::super::spark_config_dir();
    *super::super::lock_mutex(&runtime.hotkeys) =
        spark_core::HotkeySetupManager::load_or_default(&dir);
    *super::super::lock_mutex(&runtime.plugin_hotkeys) =
        spark_core::PluginHotkeyStore::load_or_default(&dir);
    let theme = load_theme_pref();
    let _ = set_theme_global(&theme);
    let locale = effective_locale();
    spark_core::set_display_locale(&locale);
    super::super::emit_host_event("locale-changed", &locale);
    super::super::emit_host_config_changed();
}
pub fn reload_index_async() -> MessageFuture {
    let runtime = install();
    Box::pin(async move {
        let task = std::sync::Arc::clone(&runtime);
        let joined = runtime.tokio.spawn_blocking(move || {
            task.engine.reload_apps();
        });
        if joined.await.is_err() {
            return "Could not reload the application index".to_string();
        }
        super::super::emit_host_config_changed();
        "Application index reloaded".to_string()
    })
}
fn run_webdav(
    operation: impl FnOnce(std::path::PathBuf) -> anyhow::Result<String> + Send + 'static,
) -> WebDavFuture {
    let runtime = install();
    Box::pin(async move {
        let joined = runtime.tokio.spawn_blocking(move || {
            let dir = super::super::spark_config_dir();
            let secret = spark_core::WebDavConfig::load_or_default(&dir).password;
            match operation(dir) {
                Ok(message) => (true, redact_secret(&message, &secret)),
                Err(err) => (false, redact_secret(&format!("{err:#}"), &secret)),
            }
        });
        let (ok, message) = joined
            .await
            .unwrap_or((false, "WebDAV task stopped".to_string()));
        WebDavFeedback {
            ok,
            message,
            config: load_webdav_config(),
        }
    })
}
fn view_from_config(config: &spark_core::WebDavConfig) -> WebDavView {
    WebDavView {
        server_url: config.server_url.clone(),
        username: config.username.clone(),
        password: config.password.clone(),
        remote_path: config.remote_path.clone(),
        auto_sync: config.auto_sync,
        last_sync_status: config.last_sync_status.clone().unwrap_or_default(),
        last_sync_label: config
            .last_sync_ms
            .map(format_unix_ms)
            .unwrap_or_else(|| "Never".to_string()),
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
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u64;
    let hour = tod / 3600;
    let minute = (tod % 3600) / 60;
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
