use serde_json::Value;
use spark_plugin_guest::{ResultItem, WindowInfo, action_exec};

use crate::score::{score_window, truncate_utf8_chars};

const MAX_DISPLAY_TITLE_CHARS: usize = 110;
const MAX_DISPLAY_APP_CHARS: usize = 48;
const BROWSE_MINIMIZED_PENALTY: i64 = 500_000;
const SEARCH_MINIMIZED_PENALTY: i64 = 650;
const SEARCH_HIDDEN_PENALTY: i64 = 450;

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
        let Some(matched) = score_window(query, &window.app_name, &window.title) else {
            continue;
        };
        let hidden = is_hidden_like(window);
        let mut score = if browsing {
            let ord = i64::try_from(ordinal).unwrap_or(999_999);
            let mut base = 1_000_000 - ord;
            if window.minimized {
                base -= BROWSE_MINIMIZED_PENALTY;
            } else if hidden {
                base -= BROWSE_MINIMIZED_PENALTY / 2;
            }
            base
        } else {
            let mut s = matched;
            if window.minimized {
                s -= SEARCH_MINIMIZED_PENALTY;
            }
            if hidden {
                s -= SEARCH_HIDDEN_PENALTY;
            }
            s
        };
        if !browsing {
            // Preserve Z-order as gentle tie-breaker among equal matches.
            score = score.saturating_mul(10) - i64::try_from(ordinal.min(9)).unwrap_or(0);
        }

        let clean_title = one_line(&window.title);
        let clean_app = one_line(&window.app_name);
        let display_title = truncate_utf8_chars(&clean_title, MAX_DISPLAY_TITLE_CHARS);
        let display_app = truncate_utf8_chars(&clean_app, MAX_DISPLAY_APP_CHARS);

        let payload = serde_json::json!({
            "pid": window.pid,
            "title": window.title,
            "window_id": window.window_id,
        })
        .to_string();

        let (subtitle, badge) = if window.minimized {
            (format!("{display_app} · Minimized"), Some("Min".to_owned()))
        } else if hidden {
            (format!("{display_app} · Hidden"), Some("Hidden".to_owned()))
        } else {
            (display_app, None)
        };

        items.push(ResultItem {
            id: format!("window-switcher:{}:{}", window.pid, window.window_id),
            title: display_title,
            subtitle,
            icon_key: "display".into(),
            badge,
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
    window.pid > 0
        && !title.is_empty()
        && title != "Item-0"
        && !title.eq_ignore_ascii_case("menubar")
        && !is_chrome(&window.app_name)
}

fn is_hidden_like(window: &WindowInfo) -> bool {
    let lower_title = window.title.to_ascii_lowercase();
    lower_title.ends_with("(hidden)")
        || lower_title.starts_with("[hidden]")
        || lower_title.contains(" · hidden")
}

fn is_chrome(name: &str) -> bool {
    let name = name.trim();
    SYSTEM_CHROME
        .iter()
        .any(|chrome| name.eq_ignore_ascii_case(chrome))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
