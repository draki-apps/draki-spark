use serde_json::Value;
use spark_plugin_guest::HostApi;

use super::rank::{Entry, cap, chrome_to_unix_us, safari_to_unix_us};

const LIMIT: &str = "[300]";
const CHROMIUM_HIDDEN: &str = "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0) FROM urls WHERE IFNULL(url, '') != '' AND IFNULL(hidden, 0) = 0 ORDER BY last_visit_time DESC LIMIT ?1";
const CHROMIUM_PLAIN: &str = "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_time, 0) FROM urls WHERE IFNULL(url, '') != '' ORDER BY last_visit_time DESC LIMIT ?1";
const SAFARI_TITLE: &str = "SELECT hi.url, COALESCE(NULLIF(hv.title, ''), hi.url), COALESCE(hi.visit_count, 1), MAX(hv.visit_time) FROM history_visits hv JOIN history_items hi ON hi.id = hv.history_item WHERE IFNULL(hi.url, '') != '' GROUP BY hi.id ORDER BY MAX(hv.visit_time) DESC LIMIT ?1";
const SAFARI_PLAIN: &str = "SELECT hi.url, hi.url, COALESCE(hi.visit_count, 1), MAX(hv.visit_time) FROM history_visits hv JOIN history_items hi ON hi.id = hv.history_item WHERE IFNULL(hi.url, '') != '' GROUP BY hi.id ORDER BY MAX(hv.visit_time) DESC LIMIT ?1";
const FIREFOX_SQL: &str = "SELECT url, IFNULL(title, ''), IFNULL(visit_count, 0), IFNULL(last_visit_date, 0) FROM moz_places WHERE IFNULL(visit_count, 0) > 0 AND IFNULL(url, '') != '' AND url NOT LIKE 'place:%' ORDER BY last_visit_date DESC LIMIT ?1";

struct Install {
    id: &'static str,
    name: &'static str,
    macos: &'static str,
    linux: &'static str,
}

const CHROMIUM: &[Install] = &[
    Install {
        id: "chrome",
        name: "Chrome",
        macos: "Library/Application Support/Google/Chrome",
        linux: ".config/google-chrome",
    },
    Install {
        id: "arc",
        name: "Arc",
        macos: "Library/Application Support/Arc/User Data",
        linux: ".config/Arc/User Data",
    },
    Install {
        id: "brave",
        name: "Brave",
        macos: "Library/Application Support/BraveSoftware/Brave-Browser",
        linux: ".config/BraveSoftware/Brave-Browser",
    },
    Install {
        id: "edge",
        name: "Edge",
        macos: "Library/Application Support/Microsoft Edge",
        linux: ".config/microsoft-edge",
    },
    Install {
        id: "vivaldi",
        name: "Vivaldi",
        macos: "Library/Application Support/Vivaldi",
        linux: ".config/vivaldi",
    },
];

pub(crate) fn collect(host: &(impl HostApi + ?Sized)) -> Result<Vec<Entry>, String> {
    let enabled: Value = serde_json::from_str(&host.browser_enabled_sources_json()?)
        .map_err(|err| format!("browser sources: {err}"))?;
    if !enabled.is_object() {
        return Err("browser sources must be a JSON object".into());
    }
    let ctx = host.get_context()?;
    let Some(home) = ctx
        .home_dir
        .as_deref()
        .map(str::trim)
        .filter(|home| !home.is_empty())
    else {
        return Ok(Vec::new());
    };
    let linux = ctx.os.eq_ignore_ascii_case("linux");
    let mut entries = Vec::new();
    for install in CHROMIUM {
        if host.is_canceled() {
            return Ok(Vec::new());
        }
        if !allows(&enabled, install.id) {
            continue;
        }
        let rel = if linux { install.linux } else { install.macos };
        entries.extend(chromium_tree(host, &join(home, rel), install.name));
    }
    if !linux && allows(&enabled, "safari") {
        entries.extend(query_rows(
            host,
            &join(home, "Library/Safari/History.db"),
            SAFARI_TITLE,
            SAFARI_PLAIN,
            "Safari",
            "Default",
            true,
        ));
    }
    if allows(&enabled, "firefox") {
        let rel = if linux {
            ".mozilla/firefox"
        } else {
            "Library/Application Support/Firefox/Profiles"
        };
        entries.extend(firefox_tree(host, &join(home, rel)));
    }
    Ok(cap(entries))
}

fn allows(enabled: &Value, id: &str) -> bool {
    enabled.get(id).and_then(Value::as_bool).unwrap_or(true)
}

fn join(home: &str, rel: &str) -> String {
    format!("{}/{}", home.trim_end_matches('/'), rel)
}

fn chromium_tree(host: &(impl HostApi + ?Sized), dir: &str, browser: &str) -> Vec<Entry> {
    let Ok(entries) = host.fs_list_dir(dir) else {
        return Vec::new();
    };
    let mut history = Vec::new();
    for entry in entries {
        if !entry.is_dir || (entry.name != "Default" && !entry.name.starts_with("Profile ")) {
            continue;
        }
        let db = format!("{}/History", entry.path.trim_end_matches('/'));
        history.extend(query_rows(
            host,
            &db,
            CHROMIUM_HIDDEN,
            CHROMIUM_PLAIN,
            browser,
            &entry.name,
            false,
        ));
    }
    history
}

fn firefox_tree(host: &(impl HostApi + ?Sized), dir: &str) -> Vec<Entry> {
    let Ok(entries) = host.fs_list_dir(dir) else {
        return Vec::new();
    };
    let mut history = Vec::new();
    for entry in entries {
        if !entry.is_dir {
            continue;
        }
        let db = format!("{}/places.sqlite", entry.path.trim_end_matches('/'));
        history.extend(query_rows(
            host,
            &db,
            FIREFOX_SQL,
            FIREFOX_SQL,
            "Firefox",
            &entry.name,
            false,
        ));
    }
    history
}

fn query_rows(
    host: &(impl HostApi + ?Sized),
    db: &str,
    primary: &str,
    fallback: &str,
    browser: &str,
    profile: &str,
    safari: bool,
) -> Vec<Entry> {
    let raw = match host.fs_sqlite_query(db, primary, LIMIT) {
        Ok(raw) => raw,
        Err(_) if primary != fallback => match host.fs_sqlite_query(db, fallback, LIMIT) {
            Ok(raw) => raw,
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };
    parse_rows(&raw, browser, profile, safari)
}

fn cell(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_rows(raw: &str, browser: &str, profile: &str, safari: bool) -> Vec<Entry> {
    let Ok(rows) = serde_json::from_str::<Vec<Vec<serde_json::Value>>>(raw) else {
        return Vec::new();
    };
    rows.into_iter()
        .filter_map(|row| {
            let url = cell(row.first()?);
            if url.is_empty() || url.starts_with("place:") {
                return None;
            }
            let title = row.get(1).map(cell).unwrap_or_default();
            let visits = row
                .get(2)
                .map(cell)
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
                .max(0);
            let stamp_owned = row.get(3).map(cell).unwrap_or_else(|| "0".into());
            let stamp = stamp_owned.as_str();
            let last = if safari {
                safari_to_unix_us(stamp)
            } else if browser == "Firefox" {
                stamp.parse().unwrap_or(0).max(0)
            } else {
                chrome_to_unix_us(stamp)
            };
            Some(Entry {
                browser: browser.to_owned(),
                profile: profile.to_owned(),
                title,
                url,
                visit_count: visits,
                last_visit_unix_us: last,
            })
        })
        .collect()
}
