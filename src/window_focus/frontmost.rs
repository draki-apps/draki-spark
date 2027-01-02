use spark_core::SummonContext;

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

fn frontmost_with_handle() -> Option<(FrontmostApp, u64, Option<String>)> {
    #[cfg(target_os = "macos")]
    {
        super::macos::frontmost_app_identity().map(|app| (app, 0, None))
    }
    #[cfg(target_os = "windows")]
    {
        super::windows::frontmost_app_with_handle()
    }
    #[cfg(target_os = "linux")]
    {
        super::linux::frontmost_app_with_handle()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// Pid, bundle id, and localized name of the current frontmost app.
///
/// Reads `processIdentifier` on `NSRunningApplication` on macOS, Win32 foreground window
/// process image on Windows, and GNOME Shell D-Bus / X11 `_NET_ACTIVE_WINDOW` on Linux.
pub fn frontmost_app_identity() -> Option<FrontmostApp> {
    frontmost_with_handle().map(|(app, _, _)| app)
}

/// Drops Spark's own process so a summon records the previously focused app.
pub fn external_frontmost(app: Option<FrontmostApp>, self_pid: i32) -> Option<FrontmostApp> {
    app.filter(|app| app.pid != self_pid)
}

/// [`frontmost_app_identity`] with this process filtered out.
///
/// Also snapshots the native window handle / XID / sequence and window title in [`SummonContext`]
/// before Spark activates its own panel, preventing post-summon foreground races.
pub fn external_frontmost_app() -> Option<FrontmostApp> {
    let self_pid = std::process::id() as i32;
    let (app, handle, title) = frontmost_with_handle()?;
    let app = external_frontmost(Some(app), self_pid)?;
    SummonContext::remember_focus_target_with_title(
        handle,
        Some(app.pid),
        app.bundle_id.as_deref(),
        title.as_deref(),
    );
    Some(app)
}

/// Native file manager is the front app when the bundle/app/exe id matches Finder,
/// Windows File Explorer, or GNOME Files (Nautilus), or when only the name is known.
pub fn is_finder_frontmost(bundle_id: Option<&str>, name: Option<&str>) -> bool {
    if let Some(bundle) = bundle_id.map(str::trim).filter(|val| !val.is_empty()) {
        if matches!(
            bundle,
            "com.apple.finder"
                | "org.gnome.Nautilus"
                | "org.gnome.NautilusDevel"
                | "org.gnome.Nautilus.desktop"
        ) {
            return true;
        }
        let exe_base = bundle.rsplit(['/', '\\']).next().unwrap_or(bundle);
        return exe_base.eq_ignore_ascii_case("explorer.exe")
            || exe_base.eq_ignore_ascii_case("nautilus");
    }
    matches!(
        name,
        Some("Finder" | "File Explorer" | "Windows Explorer" | "Files" | "Nautilus")
    )
}
