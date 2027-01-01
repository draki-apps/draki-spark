/// Frontmost application captured before Spark activates its own panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontmostApp {
    pub pid: i32,
    pub bundle_id: Option<String>,
    pub name: Option<String>,
}

/// Bundle id and localized name of the current frontmost app.
///
/// Hotkey callbacks arrive off the main thread. AppKit is read on the main queue,
/// synchronously, so Spark can capture Finder before [`crate::runtime_bridge::show_launcher`]
/// activates its own panel.
pub fn frontmost_app_info() -> Option<(Option<String>, Option<String>)> {
    frontmost_app_identity().map(|app| (app.bundle_id, app.name))
}

/// Pid, bundle id, and localized name of the current frontmost app.
///
/// Reads `processIdentifier` on `NSRunningApplication`. Returns `None` off the main
/// thread during unit tests so the harness does not hop onto the main queue.
pub fn frontmost_app_identity() -> Option<FrontmostApp> {
    #[cfg(target_os = "macos")]
    {
        super::macos::frontmost_app_identity()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Drops Spark's own process so a summon records the previously focused app.
pub fn external_frontmost(app: Option<FrontmostApp>, self_pid: i32) -> Option<FrontmostApp> {
    app.filter(|app| app.pid != self_pid)
}

/// [`frontmost_app_identity`] with this process filtered out.
pub fn external_frontmost_app() -> Option<FrontmostApp> {
    external_frontmost(frontmost_app_identity(), std::process::id() as i32)
}

/// Finder is the front app when the bundle id matches, or when only the name is known.
pub fn is_finder_frontmost(bundle_id: Option<&str>, name: Option<&str>) -> bool {
    if bundle_id == Some("com.apple.finder") {
        return true;
    }
    let bundle_missing = bundle_id.map(str::is_empty).unwrap_or(true);
    bundle_missing && name == Some("Finder")
}

/// Subscribe the primary panel to OS key-window changes. Headless handles and
/// non-macOS targets are ignored.
pub fn watch_window(window: &draki_runtime::WindowHandleRef<'_>) {
    #[cfg(target_os = "macos")]
    {
        if window.window_id() != draki_runtime::PRIMARY_WINDOW_LABEL {
            return;
        }
        let exclude_from_switcher = super::exclude_from_switcher_enabled();
        super::macos::install(window, exclude_from_switcher);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
    }
}
