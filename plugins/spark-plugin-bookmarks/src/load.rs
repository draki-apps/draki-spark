use serde_json::Value;
use spark_plugin_guest::HostApi;

use super::Bookmark;
use super::rank::{deduplicate, is_http_url};

const MAX_FOLDER_DEPTH: usize = 32;
const MAX_PROFILES_PER_ROOT: usize = 16;
const MAX_SCANNED_BOOKMARKS: usize = 4_000;
const CHROME_EPOCH_OFFSET_US: i64 = 11_644_473_600_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn detect_os(raw: &str) -> HostOs {
    match raw.trim().to_ascii_lowercase().as_str() {
        "windows" | "win32" | "win" => HostOs::Windows,
        "linux" => HostOs::Linux,
        _ => HostOs::Macos,
    }
}

struct Install {
    id: &'static str,
    name: &'static str,
    macos: &'static [&'static str],
    linux: &'static [&'static str],
    windows: &'static [&'static str],
}

const CHROMIUM: &[Install] = &[
    Install {
        id: "chrome",
        name: "Chrome",
        macos: &["Library/Application Support/Google/Chrome"],
        linux: &[
            ".config/google-chrome",
            ".var/app/com.google.Chrome/config/google-chrome",
        ],
        windows: &["AppData/Local/Google/Chrome/User Data"],
    },
    Install {
        id: "chromium",
        name: "Chromium",
        macos: &["Library/Application Support/Chromium"],
        linux: &[
            ".config/chromium",
            "snap/chromium/common/chromium",
            ".var/app/org.chromium.Chromium/config/chromium",
        ],
        windows: &["AppData/Local/Chromium/User Data"],
    },
    Install {
        id: "arc",
        name: "Arc",
        macos: &["Library/Application Support/Arc/User Data"],
        linux: &[".config/Arc/User Data"],
        windows: &[
            "AppData/Local/Arc/User Data",
            "AppData/Local/Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc/User Data",
        ],
    },
    Install {
        id: "brave",
        name: "Brave",
        macos: &["Library/Application Support/BraveSoftware/Brave-Browser"],
        linux: &[
            ".config/BraveSoftware/Brave-Browser",
            ".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser",
        ],
        windows: &["AppData/Local/BraveSoftware/Brave-Browser/User Data"],
    },
    Install {
        id: "edge",
        name: "Edge",
        macos: &["Library/Application Support/Microsoft Edge"],
        linux: &[
            ".config/microsoft-edge",
            ".var/app/com.microsoft.Edge/config/microsoft-edge",
        ],
        windows: &["AppData/Local/Microsoft/Edge/User Data"],
    },
    Install {
        id: "vivaldi",
        name: "Vivaldi",
        macos: &["Library/Application Support/Vivaldi"],
        linux: &[
            ".config/vivaldi",
            ".var/app/com.vivaldi.Vivaldi/config/vivaldi",
        ],
        windows: &["AppData/Local/Vivaldi/User Data"],
    },
];

pub(crate) fn chromium_roots(os: HostOs, home: &str) -> Vec<(&'static str, &'static str, String)> {
    let mut roots = Vec::new();
    for install in CHROMIUM {
        let rels = match os {
            HostOs::Macos => install.macos,
            HostOs::Linux => install.linux,
            HostOs::Windows => install.windows,
        };
        for rel in rels {
            roots.push((install.id, install.name, join_path(home, rel)));
        }
    }
    roots
}

pub(crate) fn firefox_roots(os: HostOs, home: &str) -> Vec<String> {
    let rels: &[&str] = match os {
        HostOs::Macos => &["Library/Application Support/Firefox/Profiles"],
        HostOs::Linux => &[
            ".mozilla/firefox",
            "snap/firefox/common/.mozilla/firefox",
            ".var/app/org.mozilla.firefox/.mozilla/firefox",
        ],
        HostOs::Windows => &["AppData/Roaming/Mozilla/Firefox/Profiles"],
    };
    rels.iter().map(|rel| join_path(home, rel)).collect()
}

pub(crate) fn collect(host: &(impl HostApi + ?Sized)) -> Result<Vec<Bookmark>, String> {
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
        .filter(|h| !h.is_empty())
    else {
        return Ok(Vec::new());
    };
    let os = detect_os(&ctx.os);
    let mut bookmarks = Vec::new();
    for (id, name, dir) in chromium_roots(os, home) {
        if host.is_canceled() {
            return Ok(Vec::new());
        }
        if !allows(&enabled, id) || bookmarks.len() >= MAX_SCANNED_BOOKMARKS {
            continue;
        }
        bookmarks.extend(chromium_tree(
            host,
            &dir,
            name,
            MAX_SCANNED_BOOKMARKS.saturating_sub(bookmarks.len()),
        ));
    }
    if allows(&enabled, "firefox") {
        for dir in firefox_roots(os, home) {
            if host.is_canceled() {
                return Ok(Vec::new());
            }
            if bookmarks.len() >= MAX_SCANNED_BOOKMARKS {
                break;
            }
            bookmarks.extend(firefox_tree(
                host,
                &dir,
                MAX_SCANNED_BOOKMARKS.saturating_sub(bookmarks.len()),
            ));
        }
    }
    Ok(deduplicate(bookmarks))
}

fn allows(enabled: &Value, id: &str) -> bool {
    enabled.get(id).and_then(Value::as_bool).unwrap_or(true)
}

pub(crate) fn join_path(base: &str, rel: &str) -> String {
    let sep = if base.contains('\\') && !base.contains('/') {
        '\\'
    } else {
        '/'
    };
    let base = base.trim_end_matches(['/', '\\']);
    let rel = rel.trim_start_matches(['/', '\\']);
    if sep == '\\' {
        format!("{base}\\{}", rel.replace('/', "\\"))
    } else {
        format!("{base}/{rel}")
    }
}

fn chromium_tree(
    host: &(impl HostApi + ?Sized),
    dir: &str,
    browser: &str,
    budget: usize,
) -> Vec<Bookmark> {
    if budget == 0 {
        return Vec::new();
    }
    let Ok(entries) = host.fs_list_dir(dir) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    let mut profiles_seen = 0_usize;
    for entry in entries {
        if !entry.is_dir || (entry.name != "Default" && !entry.name.starts_with("Profile ")) {
            continue;
        }
        profiles_seen += 1;
        if profiles_seen > MAX_PROFILES_PER_ROOT || bookmarks.len() >= budget {
            break;
        }
        let path = join_path(&entry.path, "Bookmarks");
        let Ok(bytes) = host.fs_read_bytes(&path) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let remaining = budget.saturating_sub(bookmarks.len());
        let mut parsed = parse_chromium(&text, browser, &entry.name);
        if parsed.len() > remaining {
            parsed.truncate(remaining);
        }
        bookmarks.extend(parsed);
    }
    bookmarks
}

pub(crate) fn parse_chromium(text: &str, browser: &str, profile: &str) -> Vec<Bookmark> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    if let Some(roots) = value.get("roots").and_then(Value::as_object) {
        for root in roots.values() {
            walk(root, "", browser, profile, 0, &mut bookmarks);
        }
    }
    bookmarks
}

fn walk(
    node: &Value,
    folder: &str,
    browser: &str,
    profile: &str,
    depth: usize,
    out: &mut Vec<Bookmark>,
) {
    if depth > MAX_FOLDER_DEPTH || out.len() >= MAX_SCANNED_BOOKMARKS {
        return;
    }
    let Some(object) = node.as_object() else {
        return;
    };
    let name = object.get("name").and_then(Value::as_str).unwrap_or("");
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "url" {
        if let Some(url) = object
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| is_http_url(url))
        {
            let last_used_us =
                chromium_stamp(object, "date_last_used").max(chromium_stamp(object, "date_added"));
            out.push(Bookmark {
                browser: browser.to_owned(),
                profile: profile.to_owned(),
                title: if name.trim().is_empty() {
                    url.to_owned()
                } else {
                    name.to_owned()
                },
                url: url.to_owned(),
                folder: folder.to_owned(),
                last_used_us,
                duplicate_count: 1,
            });
        }
        return;
    }
    let next = if folder.is_empty() {
        name.to_owned()
    } else if name.is_empty() {
        folder.to_owned()
    } else {
        format!("{folder} / {name}")
    };
    if let Some(children) = object.get("children").and_then(Value::as_array) {
        for child in children {
            if out.len() >= MAX_SCANNED_BOOKMARKS {
                break;
            }
            walk(child, &next, browser, profile, depth + 1, out);
        }
    }
}

fn chromium_stamp(object: &serde_json::Map<String, Value>, field: &str) -> i64 {
    let raw = object
        .get(field)
        .and_then(Value::as_str)
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    if raw <= 0 {
        0
    } else {
        raw.saturating_sub(CHROME_EPOCH_OFFSET_US).max(0)
    }
}

fn firefox_tree(host: &(impl HostApi + ?Sized), dir: &str, budget: usize) -> Vec<Bookmark> {
    if budget == 0 {
        return Vec::new();
    }
    let Ok(entries) = host.fs_list_dir(dir) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    for entry in entries.into_iter().take(MAX_PROFILES_PER_ROOT) {
        if !entry.is_dir || bookmarks.len() >= budget {
            continue;
        }
        let db = join_path(&entry.path, "places.sqlite");
        let Ok(raw) = host.fs_sqlite_query(&db, FIREFOX_SQL, "[]") else {
            continue;
        };
        let remaining = budget.saturating_sub(bookmarks.len());
        let mut parsed = rows_to_bookmarks(&raw, &entry.name);
        if parsed.len() > remaining {
            parsed.truncate(remaining);
        }
        bookmarks.extend(parsed);
    }
    bookmarks
}

const FIREFOX_SQL: &str = "SELECT IFNULL(b.title, ''), IFNULL(p.url, ''), IFNULL(parent.title, '') FROM moz_bookmarks b JOIN moz_places p ON p.id = b.fk LEFT JOIN moz_bookmarks parent ON parent.id = b.parent WHERE b.type = 1 AND IFNULL(p.url, '') NOT LIKE 'place:%' AND IFNULL(b.title, '') != '' LIMIT 4000";

fn rows_to_bookmarks(raw: &str, profile: &str) -> Vec<Bookmark> {
    let Ok(rows) = serde_json::from_str::<Vec<Vec<String>>>(raw) else {
        return Vec::new();
    };
    rows.into_iter()
        .filter_map(|row| {
            let title = row.first()?.trim().to_owned();
            let url = row.get(1)?.trim().to_owned();
            if title.is_empty() || !is_http_url(&url) {
                return None;
            }
            Some(Bookmark {
                browser: "Firefox".into(),
                profile: profile.to_owned(),
                title,
                url,
                folder: row.get(2).cloned().unwrap_or_default(),
                last_used_us: 0,
                duplicate_count: 1,
            })
        })
        .collect()
}
