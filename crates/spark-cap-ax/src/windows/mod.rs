use std::collections::HashMap;
use std::time::Duration;

use spark_plugin_sdk::macos_ax::{self, AxCallError, PlatformAccess, platform_access};

use crate::task::{blocking_within, clarify};
mod filter;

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
    match platform_access() {
        PlatformAccess::Unsupported => Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => Err(AxCallError::Untrusted),
        PlatformAccess::Ready => Ok(load_rows()),
    }
}

pub async fn list_windows_async() -> Result<Vec<WindowInfo>, AxCallError> {
    blocking_within(LIST_CAP, list_windows).await
}

/// Focus the window identified by CoreGraphics `window_id`, falling back to `title_hint`.
pub fn focus_window(pid: i32, title_hint: &str, window_id: u32) -> Result<String, AxCallError> {
    if pid <= 0 {
        return Err(AxCallError::Failed(macos_ax::ax_error_message(
            &AxCallError::Failed("invalid window target".to_owned()),
            "Window switch",
        )));
    }
    if let Some(fixture) = spark_core::bdd_fixture::active() {
        if fixture.is_accessibility_denied() {
            return Err(AxCallError::Untrusted);
        }
        if fixture.has_ax_windows() {
            return fixture
                .focus_ax_window(pid, title_hint, window_id)
                .map_err(|detail| clarify(AxCallError::Failed(detail), "Window switch"));
        }
    }
    match platform_access() {
        PlatformAccess::Unsupported => return Err(AxCallError::Unsupported),
        PlatformAccess::Untrusted => return Err(AxCallError::Untrusted),
        PlatformAccess::Ready => {}
    }
    let listed = list_windows().unwrap_or_default();
    let (index, title) = filter::resolve_focus(&listed, pid, title_hint, window_id).unwrap_or((
        usize::try_from(window_id).unwrap_or(0),
        title_hint.trim().to_owned(),
    ));
    macos_ax::focus_window(pid, index, &title).map_err(|err| clarify(err, "Window switch"))
}

pub async fn focus_window_async(
    pid: i32,
    title_hint: String,
    window_id: u32,
) -> Result<String, AxCallError> {
    blocking_within(FOCUS_CAP, move || focus_window(pid, &title_hint, window_id)).await
}

fn load_rows() -> Vec<WindowInfo> {
    let cg = crate::platform::copy_cg_records();
    let self_pid = std::process::id();
    let names = own_names();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let candidates = filter::candidate_apps(&cg, self_pid, &refs);
    let started = std::time::Instant::now();
    let mut apps = Vec::new();
    let mut bundles = HashMap::new();
    for (pid, cg_name) in candidates {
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
    filter::assemble(&cg, &apps, &bundles, self_pid, &refs)
}

fn own_names() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(path) = std::env::current_exe()
        && let Some(file) = path.file_name()
    {
        let name = file.to_string_lossy().into_owned();
        if !name.is_empty() {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod tests;
