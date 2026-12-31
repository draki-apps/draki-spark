//! Read-only bookmark search across Chromium browsers, Safari, and Firefox.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spark_core::{ItemAction, ItemKind, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::browser_config::{self, BrowserSourceStore, ChromiumInstall, EnabledBrowsers};
use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "bookmarks",
    name: "Bookmarks",
    description: "Search Chrome, Arc, Brave, Edge, Vivaldi, Safari, and Firefox bookmarks",
    trigger: "bm",
    icon_key: "bookmark",
    accent_hex: "#FF9F0A",
    category: "Web",
    placeholder: "Search bookmarks",
    debounce_ms: 40,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Bookmark {
    pub browser: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub folder: String,
}

#[derive(Clone)]
struct BookmarkSnapshot {
    generation: u64,
    bookmarks: Vec<Bookmark>,
}

#[derive(Debug, Clone)]
pub(crate) struct BookmarkRoots {
    pub chromium: Vec<ChromiumInstall>,
    pub safari_plist: Option<PathBuf>,
    pub firefox_profiles: Option<PathBuf>,
}

#[derive(Clone)]
pub(crate) struct BookmarksPlugin {
    cache: Arc<util::Cache<BookmarkSnapshot>>,
    sources: Arc<BrowserSourceStore>,
    roots: BookmarkRoots,
}

impl BookmarksPlugin {
    pub(crate) fn new(sources: Arc<BrowserSourceStore>) -> Arc<Self> {
        Self::with_roots(sources, system_roots())
    }

    pub(crate) fn with_roots(sources: Arc<BrowserSourceStore>, roots: BookmarkRoots) -> Arc<Self> {
        let plugin = Arc::new(Self {
            cache: Arc::new(util::Cache::new(Duration::from_secs(60))),
            sources: Arc::clone(&sources),
            roots,
        });
        let cache = Arc::clone(&plugin.cache);
        sources.subscribe(Arc::new(move || cache.clear()));
        plugin
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let query = util::search_text(ctx).to_owned();
        for _ in 0..3 {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            let enabled = self.sources.snapshot();
            if let Some(cached) = self.cache.get()
                && cached.generation == enabled.generation
            {
                return items_from_bookmarks(&cached.bookmarks, &query);
            }
            let roots = self.roots.clone();
            let loaded = util::blocking(cancel, move || load_bookmarks(&roots, enabled))
                .await
                .unwrap_or_default();
            if cancel.is_cancelled() {
                return Vec::new();
            }
            if self.sources.snapshot().generation == enabled.generation {
                self.cache.set(BookmarkSnapshot {
                    generation: enabled.generation,
                    bookmarks: loaded.clone(),
                });
                return items_from_bookmarks(&loaded, &query);
            }
        }
        Vec::new()
    }

    #[cfg(test)]
    pub(crate) fn prime_cache_for_test(&self) {
        self.cache.set(BookmarkSnapshot {
            generation: self.sources.snapshot().generation,
            bookmarks: vec![Bookmark {
                browser: "Chrome".to_owned(),
                profile: "Default".to_owned(),
                title: "Cached".to_owned(),
                url: "https://cached.example".to_owned(),
                folder: String::new(),
            }],
        });
    }

    #[cfg(test)]
    pub(crate) fn cache_is_primed(&self) -> bool {
        self.cache.get().is_some()
    }
}

impl BuiltinPlugin for BookmarksPlugin {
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
        _payload: &'a str,
        _cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = anyhow::Result<spark_core::PluginActionOutcome>>
                + Send
                + 'a,
        >,
    > {
        let action_id = action_id.to_owned();
        util::box_future(async move { anyhow::bail!("unsupported bookmarks action `{action_id}`") })
    }
}

pub(crate) fn items_from_bookmarks(bookmarks: &[Bookmark], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for (index, bookmark) in bookmarks.iter().enumerate() {
        let Some(score) = scorer.score(&[
            bookmark.title.as_str(),
            bookmark.url.as_str(),
            bookmark.folder.as_str(),
        ]) else {
            continue;
        };
        let subtitle = if bookmark.folder.is_empty() {
            bookmark.url.clone()
        } else {
            format!("{} · {}", bookmark.folder, bookmark.url)
        };
        items.push(util::draft_item(ItemDraft {
            id: format!(
                "bookmarks:{}:{}:{index}",
                bookmark.browser, bookmark.profile
            ),
            title: bookmark.title.clone(),
            subtitle,
            kind: ItemKind::Plugin,
            icon_key: "bookmark".to_owned(),
            path: None,
            preview_text: None,
            badge: Some(bookmark.browser.clone()),
            score,
            primary: ItemAction::OpenUrl {
                url: bookmark.url.clone(),
            },
            secondary: vec![util::named(
                "copy-url",
                "Copy URL",
                "⌘C",
                ItemAction::CopyText {
                    text: bookmark.url.clone(),
                },
            )],
        }));
    }
    items
}

fn system_roots() -> BookmarkRoots {
    BookmarkRoots {
        chromium: browser_config::chromium_installs(),
        safari_plist: browser_config::safari_bookmarks_path(),
        firefox_profiles: browser_config::firefox_profiles_dir(),
    }
}

pub(crate) fn load_bookmarks(roots: &BookmarkRoots, enabled: EnabledBrowsers) -> Vec<Bookmark> {
    let mut bookmarks = Vec::new();
    for install in &roots.chromium {
        if !enabled.allows(install.id) {
            continue;
        }
        bookmarks.extend(load_chromium_tree(&install.user_data_dir, install.name));
    }
    if enabled.allows("safari")
        && let Some(path) = &roots.safari_plist
    {
        bookmarks.extend(safari_bookmarks_from_path(path));
    }
    if enabled.allows("firefox")
        && let Some(dir) = &roots.firefox_profiles
    {
        for places in firefox_places_in(dir) {
            bookmarks.extend(read_firefox_places(&places).unwrap_or_default());
        }
    }
    bookmarks
}

fn load_chromium_tree(user_data_dir: &Path, browser: &str) -> Vec<Bookmark> {
    let Ok(entries) = std::fs::read_dir(user_data_dir) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name != "Default" && !name.starts_with("Profile ") {
            continue;
        }
        let file = entry.path().join("Bookmarks");
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        bookmarks.extend(parse_chromium_bookmarks(&text, browser, &name));
    }
    bookmarks
}

pub(crate) fn parse_chromium_bookmarks(text: &str, browser: &str, profile: &str) -> Vec<Bookmark> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    if let Some(roots) = value.get("roots").and_then(|roots| roots.as_object()) {
        for root in roots.values() {
            walk_chromium(root, "", browser, profile, &mut bookmarks);
        }
    }
    bookmarks
}

fn walk_chromium(
    node: &serde_json::Value,
    folder: &str,
    browser: &str,
    profile: &str,
    out: &mut Vec<Bookmark>,
) {
    let Some(object) = node.as_object() else {
        return;
    };
    let name = object
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let kind = object
        .get("type")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if kind == "url" {
        if let Some(url) = object.get("url").and_then(|value| value.as_str())
            && !url.is_empty()
        {
            out.push(Bookmark {
                browser: browser.to_owned(),
                profile: profile.to_owned(),
                title: if name.is_empty() {
                    url.to_owned()
                } else {
                    name.to_owned()
                },
                url: url.to_owned(),
                folder: folder.to_owned(),
            });
        }
        return;
    }
    let next_folder = if folder.is_empty() {
        name.to_owned()
    } else if name.is_empty() {
        folder.to_owned()
    } else {
        format!("{folder} / {name}")
    };
    if let Some(children) = object.get("children").and_then(|value| value.as_array()) {
        for child in children {
            walk_chromium(child, &next_folder, browser, profile, out);
        }
    }
}

pub(crate) fn safari_bookmarks_from_path(path: &Path) -> Vec<Bookmark> {
    match std::fs::read(path) {
        Ok(bytes) => parse_safari_plist(&bytes),
        Err(_) => Vec::new(),
    }
}

pub(crate) fn parse_safari_plist(bytes: &[u8]) -> Vec<Bookmark> {
    let Ok(value) = plist::Value::from_reader(std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let mut bookmarks = Vec::new();
    walk_safari(&value, "", &mut bookmarks);
    bookmarks
}

fn walk_safari(value: &plist::Value, folder: &str, out: &mut Vec<Bookmark>) {
    if let Some(array) = value.as_array() {
        for child in array {
            walk_safari(child, folder, out);
        }
        return;
    }
    let Some(dict) = value.as_dictionary() else {
        return;
    };
    let title = dict
        .get("Title")
        .or_else(|| dict.get("title"))
        .and_then(plist::Value::as_string)
        .unwrap_or("");
    let url = dict
        .get("URLString")
        .or_else(|| dict.get("URL"))
        .and_then(plist::Value::as_string)
        .filter(|url| !url.is_empty());
    if let Some(url) = url {
        out.push(Bookmark {
            browser: "Safari".to_owned(),
            profile: "Default".to_owned(),
            title: if title.is_empty() {
                url.to_owned()
            } else {
                title.to_owned()
            },
            url: url.to_owned(),
            folder: folder.to_owned(),
        });
    }
    let next_folder = if !title.is_empty() && url.is_none() {
        if folder.is_empty() {
            title.to_owned()
        } else {
            format!("{folder} / {title}")
        }
    } else {
        folder.to_owned()
    };
    if let Some(children) = dict.get("Children").and_then(plist::Value::as_array) {
        for child in children {
            walk_safari(child, &next_folder, out);
        }
    }
}

fn firefox_places_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let places = entry.path().join("places.sqlite");
        if places.is_file() {
            files.push(places);
        }
    }
    files
}

pub(crate) fn read_firefox_places(path: &Path) -> anyhow::Result<Vec<Bookmark>> {
    crate::sqlite_io::with_sqlite_readonly(path, "spark-places", query_places)
}

fn query_places(connection: &rusqlite::Connection) -> anyhow::Result<Vec<Bookmark>> {
    let mut statement = connection.prepare(
        "SELECT b.title, p.url, parent.title
         FROM moz_bookmarks b
         JOIN moz_places p ON p.id = b.fk
         LEFT JOIN moz_bookmarks parent ON parent.id = b.parent
         WHERE b.type = 1
           AND p.url NOT LIKE 'place:%'
           AND IFNULL(b.title, '') != ''",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut bookmarks = Vec::new();
    for row in rows {
        let (title, url, folder) = row?;
        bookmarks.push(Bookmark {
            browser: "Firefox".to_owned(),
            profile: "Default".to_owned(),
            title,
            url,
            folder: folder.unwrap_or_default(),
        });
    }
    Ok(bookmarks)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME_FIXTURE: &str = r#"{
        "roots": {
            "bookmark_bar": {
                "type": "folder",
                "name": "Bookmarks bar",
                "children": [
                    {"type": "url", "name": "Example", "url": "https://example.com"},
                    {
                        "type": "folder",
                        "name": "Dev",
                        "children": [
                            {"type": "url", "name": "Rust", "url": "https://www.rust-lang.org"}
                        ]
                    }
                ]
            }
        }
    }"#;

    #[test]
    fn parses_nested_chrome_bookmarks() {
        let marks = parse_chromium_bookmarks(CHROME_FIXTURE, "Chrome", "Default");
        assert_eq!(marks.len(), 2);
        let rust = marks.iter().find(|mark| mark.title == "Rust").unwrap();
        assert_eq!(rust.url, "https://www.rust-lang.org");
        assert_eq!(rust.folder, "Bookmarks bar / Dev");
        assert_eq!(rust.browser, "Chrome");
        let items = items_from_bookmarks(&marks, "rust");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].icon_key, "bookmark");
        assert_eq!(items[0].badge.as_deref(), Some("Chrome"));
        assert!(matches!(
            items[0].primary_action,
            ItemAction::OpenUrl { .. }
        ));
        assert!(matches!(
            items[0].secondary_actions[0].action,
            ItemAction::CopyText { .. }
        ));
    }

    #[test]
    fn safari_plist_parses_and_bad_input_is_empty() {
        let mut leaf = plist::Dictionary::new();
        leaf.insert("Title".into(), plist::Value::String("Apple".into()));
        leaf.insert(
            "URLString".into(),
            plist::Value::String("https://apple.com".into()),
        );
        let mut root = plist::Dictionary::new();
        root.insert("Title".into(), plist::Value::String("Favorites".into()));
        root.insert(
            "Children".into(),
            plist::Value::Array(vec![plist::Value::Dictionary(leaf)]),
        );
        let mut xml = Vec::new();
        plist::Value::Dictionary(root.clone())
            .to_writer_xml(&mut xml)
            .unwrap();
        let marks = parse_safari_plist(&xml);
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].title, "Apple");
        assert_eq!(marks[0].browser, "Safari");
        assert_eq!(marks[0].folder, "Favorites");

        let mut binary = Vec::new();
        plist::Value::Dictionary(root)
            .to_writer_binary(&mut binary)
            .unwrap();
        assert_eq!(parse_safari_plist(&binary).len(), 1);
        assert!(parse_safari_plist(b"this is not a plist").is_empty());
        let missing = std::env::temp_dir().join(format!(
            "spark-missing-safari-{}-{}.plist",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        assert!(safari_bookmarks_from_path(&missing).is_empty());
    }

    #[test]
    fn firefox_places_reads_a_locked_style_database() {
        let dir = std::env::temp_dir().join(format!(
            "spark-ff-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("places.sqlite");
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection.execute_batch(
            "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT);
             INSERT INTO moz_places (id, url) VALUES (1, 'https://mozilla.org'), (2, 'place:type=folder');
             INSERT INTO moz_bookmarks (id, type, fk, parent, title) VALUES
                (1, 2, NULL, 0, 'Menu'),
                (2, 1, 1, 1, 'Mozilla'),
                (3, 1, 2, 1, 'Skip me');",
        ).unwrap();
        drop(connection);
        let marks = read_firefox_places(&path).unwrap();
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].title, "Mozilla");
        assert_eq!(marks[0].url, "https://mozilla.org");
        assert_eq!(marks[0].folder, "Menu");
        assert_eq!(marks[0].browser, "Firefox");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn disabled_browsers_are_not_scanned_and_toggles_invalidate_cache() {
        let root = tempfile::tempdir().unwrap();
        let chrome_dir = root.path().join("chrome").join("Default");
        std::fs::create_dir_all(&chrome_dir).unwrap();
        std::fs::write(chrome_dir.join("Bookmarks"), CHROME_FIXTURE).unwrap();
        let brave_dir = root.path().join("brave").join("Default");
        std::fs::create_dir_all(&brave_dir).unwrap();
        std::fs::write(
            brave_dir.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"url","name":"Brave Only","url":"https://brave.example"}}}"#,
        )
        .unwrap();
        let firefox_dir = root.path().join("firefox").join("profile");
        std::fs::create_dir_all(&firefox_dir).unwrap();
        let places = firefox_dir.join("places.sqlite");
        let connection = rusqlite::Connection::open(&places).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT);
                 CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, title TEXT);
                 INSERT INTO moz_places (id, url) VALUES (1, 'https://firefox.example');
                 INSERT INTO moz_bookmarks (id, type, fk, parent, title) VALUES
                    (1, 2, NULL, 0, 'Menu'),
                    (2, 1, 1, 1, 'Firefox Mark');",
            )
            .unwrap();
        drop(connection);
        let safari = root.path().join("Bookmarks.plist");
        let mut leaf = plist::Dictionary::new();
        leaf.insert("Title".into(), plist::Value::String("Safari Mark".into()));
        leaf.insert(
            "URLString".into(),
            plist::Value::String("https://safari.example".into()),
        );
        let mut document = plist::Dictionary::new();
        document.insert(
            "Children".into(),
            plist::Value::Array(vec![plist::Value::Dictionary(leaf)]),
        );
        let file = std::fs::File::create(&safari).unwrap();
        plist::Value::Dictionary(document)
            .to_writer_xml(file)
            .unwrap();

        let config = tempfile::tempdir().unwrap();
        let sources = std::sync::Arc::new(BrowserSourceStore::new(config.path()));
        sources.set_enabled("brave", false).unwrap();
        sources.set_enabled("safari", false).unwrap();
        let plugin = BookmarksPlugin::with_roots(
            std::sync::Arc::clone(&sources),
            BookmarkRoots {
                chromium: vec![
                    ChromiumInstall {
                        id: "chrome",
                        name: "Chrome",
                        user_data_dir: root.path().join("chrome"),
                    },
                    ChromiumInstall {
                        id: "brave",
                        name: "Brave",
                        user_data_dir: root.path().join("brave"),
                    },
                ],
                safari_plist: Some(safari.clone()),
                firefox_profiles: Some(root.path().join("firefox")),
            },
        );
        let cancel = CancellationToken::new();
        let ctx = QueryContext {
            generation: 1,
            raw_query: "bm".to_owned(),
            trigger: Some("bm".to_owned()),
            terms: String::new(),
            limit: 50,
        };
        let items = plugin.run_query(&ctx, &cancel).await;
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.contains(&"Example"));
        assert!(titles.contains(&"Firefox Mark"));
        assert!(!titles.contains(&"Brave Only"));
        assert!(!titles.contains(&"Safari Mark"));

        std::fs::write(
            chrome_dir.join("Bookmarks"),
            r#"{"roots":{"bookmark_bar":{"type":"url","name":"Mutated Chrome","url":"https://mutated.example"}}}"#,
        )
        .unwrap();
        let cached = plugin.run_query(&ctx, &cancel).await;
        assert!(cached.iter().any(|item| item.title == "Example"));
        assert!(cached.iter().all(|item| item.title != "Mutated Chrome"));

        sources.set_enabled("chrome", false).unwrap();
        assert!(!plugin.cache_is_primed());
        let filtered = plugin.run_query(&ctx, &cancel).await;
        assert!(
            filtered
                .iter()
                .all(|item| item.badge.as_deref() != Some("Chrome"))
        );
        assert!(filtered.iter().any(|item| item.title == "Firefox Mark"));
        assert!(!brave_dir.join("Bookmarks").metadata().unwrap().is_dir());
    }
}
