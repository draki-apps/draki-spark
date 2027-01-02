#[cfg(target_os = "macos")]
use std::collections::HashMap;
use std::time::Duration;

#[cfg(target_os = "macos")]
use spark_plugin_sdk::macos_ax;
use spark_plugin_sdk::macos_ax::{AxCallError, PlatformAccess, ax_error_message};

use crate::platform::window_platform_access;
use crate::sanitize::{MAX_AX_TITLE_CHARS, sanitize_ax_text};
use crate::task::{blocking_within, clarify};
pub(crate) mod filter;

pub use filter::{WindowInfo, rank_windows};

const LIST_CAP: Duration = Duration::from_secs(2);
const FOCUS_CAP: Duration = Duration::from_secs(2);

/// Visible, focusable windows. Minimized windows stay, because focusing them restores them.
pub fn list_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if let Some(windows) = fixture.ax_windows() {
            return Ok(crate::fixture::windows_to_info(windows));
        }
    }
    match window_platform_access() {
        PlatformAccess::Unsupported => Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => Err(AxCallError::Untrusted),
        PlatformAccess::Ready => load_platform_windows(),
    }
}

pub async fn list_windows_async() -> Result<Vec<WindowInfo>, AxCallError> {
    blocking_within(LIST_CAP, list_windows).await
}

/// Focus the window identified by native `window_id`, falling back to `title_hint`.
pub fn focus_window(pid: i32, title_hint: &str, window_id: u32) -> Result<String, AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed(ax_error_message(
            &AxCallError::Failed("invalid window target".to_owned()),
            "Window switch",
        )));
    }
    let clean_hint = sanitize_ax_text(title_hint, MAX_AX_TITLE_CHARS);
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if fixture.has_ax_windows() {
            return fixture
                .focus_ax_window(pid, &clean_hint, window_id)
                .map(|title| sanitize_ax_text(&title, MAX_AX_TITLE_CHARS))
                .map_err(|detail| clarify(AxCallError::Failed(detail), "Window switch"));
        }
    }
    match window_platform_access() {
        PlatformAccess::Unsupported => return Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => return Err(AxCallError::Untrusted),
        PlatformAccess::Ready => {}
    }
    #[cfg(target_os = "macos")]
    {
        let listed = list_windows().unwrap_or_default();
        let (index, title) = filter::resolve_focus(&listed, pid, &clean_hint, window_id)
            .unwrap_or((usize::try_from(window_id).unwrap_or(0), clean_hint));
        macos_ax::focus_window(pid, index, &title)
            .map(|out| sanitize_ax_text(&out, MAX_AX_TITLE_CHARS))
            .map_err(|err| clarify(err, "Window switch"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::platform::focus_platform_window(pid, &clean_hint, window_id)
            .map(|out| sanitize_ax_text(&out, MAX_AX_TITLE_CHARS))
            .map_err(|err| clarify(err, "Window switch"))
    }
}

pub async fn focus_window_async(
    pid: i32,
    title_hint: String,
    window_id: u32,
) -> Result<String, AxCallError> {
    blocking_within(FOCUS_CAP, move || focus_window(pid, &title_hint, window_id)).await
}

fn load_platform_windows() -> Result<Vec<WindowInfo>, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        Ok(load_macos_rows())
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::platform::list_platform_windows().map_err(|err| clarify(err, "Window list"))
    }
}

#[cfg(target_os = "macos")]
fn load_macos_rows() -> Vec<WindowInfo> {
    use crate::sanitize::MAX_CANDIDATE_APPS;

    let cg = crate::platform::copy_cg_records();
    let self_pid = std::process::id();
    let own = crate::platform::own_exe_name();
    let refs: &[&str] = if own.is_empty() { &[] } else { &[own] };
    let candidates = filter::candidate_apps(&cg, self_pid, refs);
    let started = std::time::Instant::now();
    let mut apps = Vec::new();
    let mut bundles = HashMap::new();
    for (pid, cg_name) in candidates.into_iter().take(MAX_CANDIDATE_APPS) {
        if macos_ax::walk_expired(
            started,
            macos_ax::WINDOW_SCAN_BUDGET,
            std::time::Instant::now(),
        ) {
            break;
        }
        let mut app = macos_ax::copy_ax_app(pid);
        if app.app_name.trim().is_empty() {
            app.app_name = cg_name;
        }
        bundles.insert(pid, crate::platform::bundle_id(pid));
        apps.push(app);
    }
    filter::assemble(&cg, &apps, &bundles, self_pid, refs)
}

#[cfg(test)]
mod tests;
