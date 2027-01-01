use serde_json::Value;
use spark_plugin_guest::{ResultItem, WindowInfo, action_exec, fuzzy_score};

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

pub(crate) struct Target {
    pub pid: u32,
    pub title: String,
    pub window_id: u32,
}

pub(crate) fn rank(windows: &[WindowInfo], query: &str, limit: u32) -> Vec<ResultItem> {
    let browsing = query.trim().is_empty();
    let mut items = Vec::new();
    for (ordinal, window) in windows.iter().filter(|window| listed(window)).enumerate() {
        let combined = format!("{} {}", window.app_name, window.title);
        let Some(matched) = fuzzy_score(query, &[&window.title, &window.app_name, &combined])
        else {
            continue;
        };
        let score = if browsing {
            1_000_000 - i64::try_from(ordinal).unwrap_or(i64::MAX)
        } else {
            matched
        };
        let payload = serde_json::json!({
            "pid": window.pid,
            "title": window.title,
            "window_id": window.window_id,
        })
        .to_string();
        items.push(ResultItem {
            id: format!("window-switcher:{}:{}", window.pid, window.window_id),
            title: window.title.clone(),
            subtitle: if window.minimized {
                format!("{} · Minimized", window.app_name)
            } else {
                window.app_name.clone()
            },
            icon_key: "display".into(),
            badge: window.minimized.then(|| "Min".to_owned()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: action_exec("focus", "Focus", payload),
            secondary_actions: Vec::new(),
            control: None,
        });
    }
    if items.is_empty() && browsing {
        return vec![hint()];
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}

pub(crate) fn decode(payload: &str) -> Option<Target> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    let window_id = u32::try_from(value.get("window_id")?.as_u64()?).ok()?;
    let title = value.get("title")?.as_str()?.trim().to_owned();
    if pid == 0 || title.is_empty() {
        return None;
    }
    Some(Target {
        pid,
        title,
        window_id,
    })
}

fn listed(window: &WindowInfo) -> bool {
    let title = window.title.trim();
    !title.is_empty()
        && title != "Item-0"
        && !title.eq_ignore_ascii_case("menubar")
        && !is_chrome(&window.app_name)
}

fn is_chrome(name: &str) -> bool {
    let name = name.trim();
    SYSTEM_CHROME
        .iter()
        .any(|chrome| name.eq_ignore_ascii_case(chrome))
}

fn hint() -> ResultItem {
    ResultItem {
        id: "window-switcher:hint:empty".into(),
        title: "No open windows".into(),
        subtitle: "Ordinary app windows will show up here".into(),
        icon_key: "display".into(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: action_exec("focus", "Focus", "{}"),
        secondary_actions: Vec::new(),
        control: None,
    }
}
