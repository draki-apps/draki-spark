//! Window Switcher (`win`): fuzzy-find an open window and focus it.

use std::collections::HashSet;
use std::time::Instant;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::macos_ax::{self, AxApp, AxWindow, CgWindow, PlatformAccess};
use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "window-switcher",
    name: "Window Switcher",
    description: "Jump to any open window by title or app name",
    trigger: "win",
    icon_key: "display",
    accent_hex: "#0A84FF",
    category: "System",
    placeholder: "Switch to any open window...",
    debounce_ms: 40,
};

const SYSTEM_CHROME: &[&str] = &[
    "Window Server",
    "Dock",
    "SystemUIServer",
    "Control Center",
    "Notification Center",
    "Spotlight",
    "Wallpaper",
    "loginwindow",
    "ScreenSaverEngine",
    "TextInputMenuAgent",
    "Universal Control",
    "WindowManager",
    "CursorUIViewService",
    "ViewBridgeAuxiliary",
    "AccessibilityUIServer",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowRow {
    pub pid: i32,
    pub app_name: String,
    pub window_title: String,
    pub window_index: usize,
    pub is_minimized: bool,
}

#[derive(Clone, Default)]
pub(crate) struct WindowSwitcherPlugin;

impl WindowSwitcherPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() || !triggered(ctx) {
            return Vec::new();
        }
        let query = util::search_text(ctx).to_owned();
        let access = macos_ax::platform_access();
        if access != PlatformAccess::Ready {
            return present_windows(access, &[], &query);
        }
        let self_pid = std::process::id();
        let names = own_process_names();
        let loaded = util::blocking(cancel, move || load_rows(self_pid, &names)).await;
        match loaded {
            None => Vec::new(),
            Some(Err(blocked)) => present_windows(blocked, &[], &query),
            Some(Ok(rows)) => present_windows(PlatformAccess::Ready, &rows, &query),
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "focus" {
            anyhow::bail!("unsupported window action `{action_id}`");
        }
        let Some((pid, index, title)) = decode_window_action(payload) else {
            anyhow::bail!("invalid window target");
        };
        let title_for_task = title.clone();
        let focused = util::blocking(cancel, move || {
            macos_ax::focus_window(pid, index, &title_for_task)
        })
        .await;
        let focused = focused.ok_or_else(|| anyhow::anyhow!("cancelled"))?;
        match focused {
            Ok(shown) => Ok(util::outcome(format!("Switched to {shown}"), true)),
            Err(err) => Err(anyhow::anyhow!(macos_ax::ax_error_message(
                &err,
                "Window switch"
            ))),
        }
    }
}

impl BuiltinPlugin for WindowSwitcherPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

fn triggered(ctx: &QueryContext) -> bool {
    util::normalized_trigger(ctx).is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger))
}

fn own_process_names() -> Vec<String> {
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

fn load_rows(self_pid: u32, self_names: &[String]) -> Result<Vec<WindowRow>, PlatformAccess> {
    let access = macos_ax::platform_access();
    if access != PlatformAccess::Ready {
        return Err(access);
    }
    let cg = macos_ax::copy_cg_windows();
    let refs: Vec<&str> = self_names.iter().map(String::as_str).collect();
    let candidates = candidate_apps(&cg, self_pid, &refs);
    let started = Instant::now();
    let mut apps = Vec::new();
    for (pid, cg_name) in candidates {
        if macos_ax::walk_expired(started, macos_ax::WINDOW_SCAN_BUDGET, Instant::now()) {
            break;
        }
        let mut app = macos_ax::copy_ax_app(pid);
        if app.app_name.trim().is_empty() {
            app.app_name = cg_name;
        }
        apps.push(app);
    }
    Ok(assemble_windows(&cg, &apps, self_pid, &refs))
}

pub(crate) fn is_own_process(pid: i32, app_name: &str, self_pid: u32, self_names: &[&str]) -> bool {
    if u32::try_from(pid).ok() == Some(self_pid) {
        return true;
    }
    let app_name = app_name.trim();
    !app_name.is_empty()
        && self_names
            .iter()
            .any(|name| !name.is_empty() && app_name.eq_ignore_ascii_case(name))
}

pub(crate) fn is_system_chrome(name: &str) -> bool {
    let name = name.trim();
    SYSTEM_CHROME
        .iter()
        .any(|chrome| name.eq_ignore_ascii_case(chrome))
}

pub(crate) fn is_decoration_title(title: &str) -> bool {
    let title = title.trim();
    title.is_empty() || title == "Item-0" || title.eq_ignore_ascii_case("menubar")
}

fn visible_alpha(alpha: f64) -> bool {
    alpha.is_finite() && alpha > 0.01
}

pub(crate) fn candidate_apps(
    cg: &[CgWindow],
    self_pid: u32,
    self_names: &[&str],
) -> Vec<(i32, String)> {
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for window in cg {
        if !cg_window_is_candidate(window, self_pid, self_names) {
            continue;
        }
        if seen.insert(window.pid) {
            apps.push((window.pid, window.owner.trim().to_owned()));
        }
    }
    apps
}

fn cg_window_is_candidate(window: &CgWindow, self_pid: u32, self_names: &[&str]) -> bool {
    window.pid > 0
        && window.layer == 0
        && visible_alpha(window.alpha)
        && !window.owner.trim().is_empty()
        && !is_own_process(window.pid, &window.owner, self_pid, self_names)
        && !is_system_chrome(&window.owner)
}

pub(crate) fn assemble_windows(
    cg: &[CgWindow],
    ax_apps: &[AxApp],
    self_pid: u32,
    self_names: &[&str],
) -> Vec<WindowRow> {
    let mut rows = Vec::new();
    for (pid, cg_name) in candidate_apps(cg, self_pid, self_names) {
        if let Some(app) = ax_apps.iter().find(|app| app.pid == pid)
            && !app.windows.is_empty()
        {
            let app_name = preferred_name(&app.app_name, &cg_name);
            if is_system_chrome(&app_name) || is_own_process(pid, &app_name, self_pid, self_names) {
                continue;
            }
            for (index, window) in app.windows.iter().enumerate() {
                if !ax_window_listed(window) {
                    continue;
                }
                rows.push(WindowRow {
                    pid,
                    app_name: app_name.clone(),
                    window_title: window.title.trim().to_owned(),
                    window_index: index,
                    is_minimized: window.minimized,
                });
            }
            continue;
        }
        let mut index = 0usize;
        for window in cg
            .iter()
            .filter(|window| window.pid == pid && window.layer == 0)
        {
            if is_decoration_title(&window.title) {
                continue;
            }
            rows.push(WindowRow {
                pid,
                app_name: preferred_name("", &cg_name),
                window_title: window.title.trim().to_owned(),
                window_index: index,
                is_minimized: !window.onscreen,
            });
            index += 1;
        }
    }
    rows
}

fn ax_window_listed(window: &AxWindow) -> bool {
    if is_decoration_title(&window.title) {
        return false;
    }
    let subrole = window.subrole.to_ascii_lowercase();
    !subrole.contains("separator") && !subrole.contains("decorative")
}

fn preferred_name(primary: &str, fallback: &str) -> String {
    let primary = primary.trim();
    if primary.is_empty() {
        fallback.trim().to_owned()
    } else {
        primary.to_owned()
    }
}

/// Prefer the window whose title still matches, then the original index.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn pick_window_index(titles: &[&str], index: usize, title: &str) -> Option<usize> {
    let wanted = title.trim();
    if !wanted.is_empty() && index < titles.len() && titles[index].trim() == wanted {
        return Some(index);
    }
    if !wanted.is_empty()
        && let Some(found) = titles
            .iter()
            .position(|candidate| candidate.trim() == wanted)
    {
        return Some(found);
    }
    if index < titles.len() && !titles[index].trim().is_empty() {
        return Some(index);
    }
    None
}

pub(crate) fn encode_window_action(row: &WindowRow) -> String {
    format!("{}:{}:{}", row.pid, row.window_index, row.window_title)
}

pub(crate) fn decode_window_action(payload: &str) -> Option<(i32, usize, String)> {
    let mut parts = payload.trim().splitn(3, ':');
    let pid: i32 = parts.next()?.parse().ok()?;
    let index: usize = parts.next()?.parse().ok()?;
    let title = parts.next()?.to_owned();
    if pid <= 0 || title.trim().is_empty() {
        return None;
    }
    Some((pid, index, title))
}

pub(crate) fn present_windows(
    access: PlatformAccess,
    rows: &[WindowRow],
    query: &str,
) -> Vec<SearchItem> {
    match access {
        PlatformAccess::Untrusted => vec![permission_item()],
        PlatformAccess::Unsupported => vec![unsupported_item()],
        PlatformAccess::Ready if rows.is_empty() && query.trim().is_empty() => {
            vec![empty_windows_item()]
        }
        PlatformAccess::Ready => items_from_windows(rows, query),
    }
}

pub(crate) fn items_from_windows(rows: &[WindowRow], query: &str) -> Vec<SearchItem> {
    let browsing = query.trim().is_empty();
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for (ordinal, row) in rows.iter().enumerate() {
        let combined = format!("{} {}", row.app_name, row.window_title);
        let Some(matched) = scorer.score(&[
            row.window_title.as_str(),
            row.app_name.as_str(),
            combined.as_str(),
        ]) else {
            continue;
        };
        let score = if browsing {
            1_000_000 - i64::try_from(ordinal).unwrap_or(i64::MAX)
        } else {
            matched
        };
        let subtitle = if row.is_minimized {
            format!("{} · Minimized", row.app_name)
        } else {
            row.app_name.clone()
        };
        let payload = encode_window_action(row);
        items.push(util::draft_item(ItemDraft {
            id: format!("window-switcher:{}:{}", row.pid, row.window_index),
            title: row.window_title.clone(),
            subtitle,
            kind: ItemKind::Application,
            icon_key: META.icon_key.to_owned(),
            path: None,
            preview_text: None,
            badge: row.is_minimized.then(|| "Min".to_owned()),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "focus".to_owned(),
                payload,
            },
            secondary: Vec::new(),
        }));
    }
    util::sort_items(&mut items);
    items
}

fn permission_item() -> SearchItem {
    macos_ax::accessibility_permission_item(
        META.id,
        META.icon_key,
        "Allow Spark in System Settings → Privacy & Security → Accessibility",
    )
}

fn unsupported_item() -> SearchItem {
    hint_item(
        "window-switcher:hint:platform",
        "Window Switcher requires macOS",
        "Accessibility window switching is unavailable on this platform",
    )
}

fn empty_windows_item() -> SearchItem {
    hint_item(
        "window-switcher:hint:empty",
        "No open windows",
        "Ordinary app windows will show up here",
    )
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cg(pid: i32, owner: &str, title: &str, layer: i32, onscreen: bool, alpha: f64) -> CgWindow {
        CgWindow {
            pid,
            owner: owner.to_owned(),
            title: title.to_owned(),
            layer,
            onscreen,
            alpha,
        }
    }

    fn ax(pid: i32, app: &str, windows: Vec<AxWindow>) -> AxApp {
        AxApp {
            pid,
            app_name: app.to_owned(),
            windows,
        }
    }

    fn ax_window(title: &str, minimized: bool) -> AxWindow {
        AxWindow {
            title: title.to_owned(),
            minimized,
            subrole: String::new(),
        }
    }

    #[test]
    fn filters_spark_chrome_and_untitled_windows() {
        let self_pid = 42u32;
        let cg_windows = vec![
            cg(42, "draki-spark", "Draki Spark", 0, true, 1.0),
            cg(7, "Spark", "Inbox", 0, true, 1.0),
            cg(8, "Window Server", "Item-0", 0, true, 1.0),
            cg(9, "Dock", "", 0, true, 1.0),
            cg(10, "Code", "", 0, true, 1.0),
            cg(10, "Code", "Menubar", 0, true, 1.0),
            cg(11, "Notes", "Floating", 3, true, 1.0),
            cg(12, "Ghost", "Hidden", 0, true, 0.0),
            cg(13, "Safari", "  ", 0, false, 1.0),
        ];
        let ax_apps = vec![ax(
            10,
            "Code",
            vec![
                ax_window("", false),
                ax_window("fastnet — notes", false),
                AxWindow {
                    title: "panel".to_owned(),
                    minimized: false,
                    subrole: "AXDecorative".to_owned(),
                },
                ax_window("Item-0", true),
            ],
        )];
        let rows = assemble_windows(&cg_windows, &ax_apps, self_pid, &["draki-spark"]);
        let titles: Vec<_> = rows.iter().map(|row| row.window_title.as_str()).collect();
        assert_eq!(titles, ["Inbox", "fastnet — notes"]);
        assert_eq!(rows[0].app_name, "Spark");
        assert_eq!(rows[0].pid, 7);
        assert!(!rows[0].is_minimized);
        assert_eq!(rows[1].pid, 10);
        assert_eq!(rows[1].window_index, 1);
        assert_eq!(rows[1].app_name, "Code");
        assert!(!rows[1].is_minimized);
    }

    #[test]
    fn fastnet_query_hits_one_of_three_code_windows() {
        let rows = vec![
            WindowRow {
                pid: 10,
                app_name: "Code".to_owned(),
                window_title: "main.rs — spark".to_owned(),
                window_index: 0,
                is_minimized: false,
            },
            WindowRow {
                pid: 10,
                app_name: "Code".to_owned(),
                window_title: "fastnet — notes".to_owned(),
                window_index: 1,
                is_minimized: false,
            },
            WindowRow {
                pid: 10,
                app_name: "Code".to_owned(),
                window_title: "README".to_owned(),
                window_index: 2,
                is_minimized: true,
            },
            WindowRow {
                pid: 11,
                app_name: "Safari".to_owned(),
                window_title: "Apple".to_owned(),
                window_index: 0,
                is_minimized: false,
            },
        ];
        let hits = items_from_windows(&rows, "fastnet");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "fastnet — notes");
        assert_eq!(hits[0].subtitle, "Code");
        let (pid, index, title) = decode_window_action(match &hits[0].primary_action {
            ItemAction::ExecutePlugin {
                payload, action_id, ..
            } => {
                assert_eq!(action_id, "focus");
                payload
            }
            other => panic!("unexpected action {other:?}"),
        })
        .unwrap();
        assert_eq!((pid, index, title.as_str()), (10, 1, "fastnet — notes"));

        let by_app = items_from_windows(&rows, "code");
        assert_eq!(by_app.len(), 3);
        assert!(by_app.iter().all(|item| item.subtitle.starts_with("Code")));

        let listed = items_from_windows(&rows, "");
        assert_eq!(
            listed
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            ["main.rs — spark", "fastnet — notes", "README", "Apple"]
        );
        assert_eq!(listed[2].badge.as_deref(), Some("Min"));
        assert!(listed[2].subtitle.contains("Minimized"));
    }

    #[test]
    fn untrusted_access_returns_the_settings_guide() {
        let rows = vec![WindowRow {
            pid: 1,
            app_name: "Code".to_owned(),
            window_title: "fastnet".to_owned(),
            window_index: 0,
            is_minimized: false,
        }];
        let guide = present_windows(PlatformAccess::Untrusted, &rows, "fastnet");
        assert_eq!(guide.len(), 1);
        assert_eq!(guide[0].title, "Grant Accessibility Permission");
        match &guide[0].primary_action {
            ItemAction::OpenUrl { url } => {
                assert_eq!(url, macos_ax::ACCESSIBILITY_SETTINGS_URL);
            }
            other => panic!("unexpected action {other:?}"),
        }
        let unsupported = present_windows(PlatformAccess::Unsupported, &rows, "");
        assert_eq!(unsupported[0].title, "Window Switcher requires macOS");
        let empty = present_windows(PlatformAccess::Ready, &[], "");
        assert_eq!(empty[0].title, "No open windows");
        assert!(present_windows(PlatformAccess::Ready, &[], "fastnet").is_empty());
    }

    #[test]
    fn pick_window_prefers_title_when_indices_shift() {
        let titles = ["main.rs — spark", "README", "fastnet — notes"];
        assert_eq!(pick_window_index(&titles, 0, "fastnet — notes"), Some(2));
        assert_eq!(pick_window_index(&titles, 1, "README"), Some(1));
        assert_eq!(pick_window_index(&titles, 0, "missing"), Some(0));
        assert_eq!(pick_window_index(&["", ""], 3, ""), None);
        let encoded = encode_window_action(&WindowRow {
            pid: 9,
            app_name: "Code".to_owned(),
            window_title: "a:b:c".to_owned(),
            window_index: 4,
            is_minimized: false,
        });
        assert_eq!(
            decode_window_action(&encoded),
            Some((9, 4, "a:b:c".to_owned()))
        );
        assert!(decode_window_action("0:1:title").is_none());
        assert!(decode_window_action("nope").is_none());
    }

    #[tokio::test]
    async fn execute_rejects_unknown_actions_and_bad_payloads() {
        let plugin = WindowSwitcherPlugin::new();
        let cancel = CancellationToken::new();
        let err = plugin
            .run_execute("close", "10:0:Title", &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported window action"));
        let err = plugin
            .run_execute("focus", "not-a-window", &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("invalid window target"));
        let canceled = CancellationToken::new();
        canceled.cancel();
        let err = plugin
            .run_execute("focus", "10:0:Title", &canceled)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"));
    }

    #[test]
    fn metadata_matches_the_window_switcher_contract() {
        assert_eq!(META.id, "window-switcher");
        assert_eq!(META.trigger, "win");
        assert_eq!(META.icon_key, "display");
        assert_eq!(META.accent_hex, "#0A84FF");
        assert_eq!(META.category, "System");
        assert_eq!(META.placeholder, "Switch to any open window...");
        assert_eq!(META.debounce_ms, 40);
    }
}
