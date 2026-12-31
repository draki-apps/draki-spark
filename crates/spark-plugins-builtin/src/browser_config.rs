//! Shared on/off switches for the browsers bookmarks and history are allowed to read.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::util;

const FILE_NAME: &str = "browser_sources.json";

const BROWSERS: &[(&str, &str)] = &[
    ("chrome", "Chrome"),
    ("arc", "Arc"),
    ("brave", "Brave"),
    ("edge", "Edge"),
    ("vivaldi", "Vivaldi"),
    ("safari", "Safari"),
    ("firefox", "Firefox"),
];

/// One browser row for settings: stable id, display name, and whether scans may touch it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSourceCard {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ChromiumInstall {
    pub id: &'static str,
    pub name: &'static str,
    pub user_data_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EnabledBrowsers {
    pub generation: u64,
    chrome: bool,
    arc: bool,
    brave: bool,
    edge: bool,
    vivaldi: bool,
    safari: bool,
    firefox: bool,
}

impl EnabledBrowsers {
    fn all_on(generation: u64) -> Self {
        Self {
            generation,
            chrome: true,
            arc: true,
            brave: true,
            edge: true,
            vivaldi: true,
            safari: true,
            firefox: true,
        }
    }

    pub(crate) fn allows(self, id: &str) -> bool {
        match id {
            "chrome" => self.chrome,
            "arc" => self.arc,
            "brave" => self.brave,
            "edge" => self.edge,
            "vivaldi" => self.vivaldi,
            "safari" => self.safari,
            "firefox" => self.firefox,
            _ => false,
        }
    }

    fn set(&mut self, id: &str, enabled: bool) {
        match id {
            "chrome" => self.chrome = enabled,
            "arc" => self.arc = enabled,
            "brave" => self.brave = enabled,
            "edge" => self.edge = enabled,
            "vivaldi" => self.vivaldi = enabled,
            "safari" => self.safari = enabled,
            "firefox" => self.firefox = enabled,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BrowserSourceFile {
    #[serde(default = "default_true")]
    chrome: bool,
    #[serde(default = "default_true")]
    arc: bool,
    #[serde(default = "default_true")]
    brave: bool,
    #[serde(default = "default_true")]
    edge: bool,
    #[serde(default = "default_true")]
    vivaldi: bool,
    #[serde(default = "default_true")]
    safari: bool,
    #[serde(default = "default_true")]
    firefox: bool,
}

fn default_true() -> bool {
    true
}

impl From<EnabledBrowsers> for BrowserSourceFile {
    fn from(enabled: EnabledBrowsers) -> Self {
        Self {
            chrome: enabled.chrome,
            arc: enabled.arc,
            brave: enabled.brave,
            edge: enabled.edge,
            vivaldi: enabled.vivaldi,
            safari: enabled.safari,
            firefox: enabled.firefox,
        }
    }
}

type Listener = Arc<dyn Fn() + Send + Sync>;

/// Persisted browser source switches. Missing or corrupt files fall back to every browser on.
pub(crate) struct BrowserSourceStore {
    path: PathBuf,
    state: Mutex<EnabledBrowsers>,
    listeners: Mutex<Vec<Listener>>,
}

impl BrowserSourceStore {
    pub(crate) fn new(config_dir: impl AsRef<Path>) -> Self {
        let path = config_dir.as_ref().join(FILE_NAME);
        Self {
            state: Mutex::new(load_enabled(&path)),
            path,
            listeners: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn subscribe(&self, listener: Listener) {
        util::lock(&self.listeners).push(listener);
    }

    pub(crate) fn snapshot(&self) -> EnabledBrowsers {
        *util::lock(&self.state)
    }

    pub(crate) fn list(&self) -> Vec<BrowserSourceCard> {
        cards(self.snapshot())
    }

    pub(crate) fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
    ) -> anyhow::Result<Vec<BrowserSourceCard>> {
        let Some(canonical) = canonical_id(id) else {
            anyhow::bail!("unknown browser source `{id}`");
        };
        let mut state = util::lock(&self.state);
        if state.allows(canonical) == enabled {
            return Ok(cards(*state));
        }
        let previous = *state;
        state.set(canonical, enabled);
        state.generation = state.generation.wrapping_add(1);
        if let Err(err) = write_enabled(&self.path, *state) {
            *state = previous;
            return Err(err);
        }
        let listed = cards(*state);
        drop(state);
        self.notify();
        Ok(listed)
    }

    fn notify(&self) {
        let listeners = util::lock(&self.listeners).clone();
        for listener in listeners {
            listener();
        }
    }
}

fn canonical_id(id: &str) -> Option<&'static str> {
    let trimmed = id.trim();
    BROWSERS
        .iter()
        .find(|(browser_id, _)| browser_id.eq_ignore_ascii_case(trimmed))
        .map(|(browser_id, _)| *browser_id)
}

fn cards(enabled: EnabledBrowsers) -> Vec<BrowserSourceCard> {
    BROWSERS
        .iter()
        .map(|(id, name)| BrowserSourceCard {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            enabled: enabled.allows(id),
        })
        .collect()
}

fn load_enabled(path: &Path) -> EnabledBrowsers {
    let Ok(bytes) = std::fs::read(path) else {
        return EnabledBrowsers::all_on(0);
    };
    parse_enabled(&bytes).unwrap_or_else(|| EnabledBrowsers::all_on(0))
}

fn parse_enabled(bytes: &[u8]) -> Option<EnabledBrowsers> {
    let file = serde_json::from_slice::<BrowserSourceFile>(bytes).ok()?;
    Some(EnabledBrowsers {
        generation: 0,
        chrome: file.chrome,
        arc: file.arc,
        brave: file.brave,
        edge: file.edge,
        vivaldi: file.vivaldi,
        safari: file.safari,
        firefox: file.firefox,
    })
}

fn write_enabled(path: &Path, enabled: EnabledBrowsers) -> anyhow::Result<()> {
    let bytes = serde_json::to_vec_pretty(&BrowserSourceFile::from(enabled))
        .context("encode browser sources")?;
    util::write_atomic(path, &bytes)
}

pub(crate) fn chromium_installs() -> Vec<ChromiumInstall> {
    let mut installs = Vec::new();
    let home = dirs::home_dir();
    let config = dirs::config_dir();
    let local = dirs::data_local_dir();
    let push = |installs: &mut Vec<ChromiumInstall>,
                id: &'static str,
                name: &'static str,
                path: Option<PathBuf>| {
        if let Some(user_data_dir) = path {
            installs.push(ChromiumInstall {
                id,
                name,
                user_data_dir,
            });
        }
    };
    match util::host_os() {
        util::HostOs::Macos => {
            if let Some(home) = home {
                let support = home.join("Library/Application Support");
                for (id, name, relative) in [
                    ("chrome", "Chrome", "Google/Chrome"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser"),
                    ("edge", "Edge", "Microsoft Edge"),
                    ("vivaldi", "Vivaldi", "Vivaldi"),
                ] {
                    push(&mut installs, id, name, Some(support.join(relative)));
                }
            }
        }
        util::HostOs::Linux => {
            if let Some(config) = config {
                for (id, name, relative) in [
                    ("chrome", "Chrome", "google-chrome"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser"),
                    ("edge", "Edge", "microsoft-edge"),
                    ("vivaldi", "Vivaldi", "vivaldi"),
                ] {
                    push(&mut installs, id, name, Some(config.join(relative)));
                }
            }
        }
        util::HostOs::Windows => {
            if let Some(local) = local {
                for (id, name, relative) in [
                    ("chrome", "Chrome", "Google/Chrome/User Data"),
                    ("arc", "Arc", "Arc/User Data"),
                    ("brave", "Brave", "BraveSoftware/Brave-Browser/User Data"),
                    ("edge", "Edge", "Microsoft/Edge/User Data"),
                    ("vivaldi", "Vivaldi", "Vivaldi/User Data"),
                ] {
                    push(&mut installs, id, name, Some(local.join(relative)));
                }
            }
        }
    }
    installs
}

pub(crate) fn firefox_profiles_dir() -> Option<PathBuf> {
    match util::host_os() {
        util::HostOs::Macos => {
            Some(dirs::home_dir()?.join("Library/Application Support/Firefox/Profiles"))
        }
        util::HostOs::Linux => Some(dirs::home_dir()?.join(".mozilla/firefox")),
        util::HostOs::Windows => Some(dirs::config_dir()?.join("Mozilla/Firefox/Profiles")),
    }
}

pub(crate) fn safari_bookmarks_path() -> Option<PathBuf> {
    safari_support_dir().map(|dir| dir.join("Bookmarks.plist"))
}

pub(crate) fn safari_history_path() -> Option<PathBuf> {
    safari_support_dir().map(|dir| dir.join("History.db"))
}

fn safari_support_dir() -> Option<PathBuf> {
    if util::host_os() != util::HostOs::Macos {
        return None;
    }
    Some(dirs::home_dir()?.join("Library/Safari"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_partial_and_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = BrowserSourceStore::new(dir.path());
        assert!(store.list().iter().all(|card| card.enabled));
        assert!(!dir.path().join(FILE_NAME).exists());

        std::fs::write(dir.path().join(FILE_NAME), r#"{"edge":false,"extra":1}"#).unwrap();
        let store = BrowserSourceStore::new(dir.path());
        let cards = store.list();
        assert!(cards.iter().any(|card| card.id == "edge" && !card.enabled));
        assert!(cards.iter().any(|card| card.id == "chrome" && card.enabled));
        assert_eq!(
            cards
                .iter()
                .map(|card| card.id.as_str())
                .collect::<Vec<_>>(),
            [
                "chrome", "arc", "brave", "edge", "vivaldi", "safari", "firefox"
            ]
        );

        for corrupt in [b"{".as_slice(), b"[]".as_slice(), br#"{"chrome":"no"}"#] {
            std::fs::write(dir.path().join(FILE_NAME), corrupt).unwrap();
            let store = BrowserSourceStore::new(dir.path());
            assert!(
                store.list().iter().all(|card| card.enabled),
                "corrupt payload should fall back to all enabled: {corrupt:?}"
            );
        }
    }

    #[test]
    fn set_enabled_round_trips_and_rejects_unknown_ids() {
        let dir = tempfile::tempdir().unwrap();
        let store = BrowserSourceStore::new(dir.path());
        let err = store.set_enabled("opera", false).unwrap_err();
        assert!(err.to_string().contains("unknown browser source"));
        assert!(!dir.path().join(FILE_NAME).exists());

        let updated = store.set_enabled("  SaFaRi ", false).unwrap();
        assert!(
            updated
                .iter()
                .any(|card| card.id == "safari" && !card.enabled)
        );
        assert!(
            updated
                .iter()
                .any(|card| card.id == "firefox" && card.enabled)
        );
        let reloaded = BrowserSourceStore::new(dir.path());
        assert!(!reloaded.snapshot().allows("safari"));
        assert!(reloaded.snapshot().allows("chrome"));
        assert_eq!(store.set_enabled("safari", false).unwrap(), store.list());
    }

    #[test]
    fn failed_write_keeps_the_previous_switches() {
        let dir = tempfile::tempdir().unwrap();
        let store = BrowserSourceStore::new(dir.path());
        std::fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
        let err = store.set_enabled("chrome", false).unwrap_err();
        assert!(!err.to_string().is_empty());
        assert!(store.list().iter().all(|card| card.enabled));
        assert_eq!(store.snapshot().generation, 0);
    }

    #[test]
    fn listeners_fire_only_after_a_real_change() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(BrowserSourceStore::new(dir.path()));
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        store.subscribe(Arc::new(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        store.set_enabled("chrome", true).unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0);
        store.set_enabled("chrome", false).unwrap();
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(store.snapshot().generation, 1);
    }
}
