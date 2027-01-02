//! Shared on/off switches for the browsers bookmarks and history are allowed to read.

use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::util;

mod installs;

#[cfg(test)]
mod tests;

pub use installs::{
    chromium_installs, firefox_profiles_dir, safari_bookmarks_path, safari_history_path,
};

const FILE_NAME: &str = "browser_sources.json";
const MAX_CONFIG_BYTES: usize = 64 * 1024;
const UTF8_BOM: &[u8; 3] = &[0xEF, 0xBB, 0xBF];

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromiumInstall {
    pub id: &'static str,
    pub name: &'static str,
    pub user_data_dir: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnabledBrowsers {
    pub generation: u64,
    chrome: bool,
    arc: bool,
    brave: bool,
    edge: bool,
    vivaldi: bool,
    safari: bool,
    firefox: bool,
}

impl Default for EnabledBrowsers {
    fn default() -> Self {
        Self::all_on(0)
    }
}

impl EnabledBrowsers {
    pub const fn all_on(generation: u64) -> Self {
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

    pub fn allows(self, id: &str) -> bool {
        match id {
            "chrome" => self.chrome,
            "arc" => self.arc,
            "brave" => self.brave,
            "edge" => self.edge,
            "vivaldi" => self.vivaldi,
            "safari" => self.safari,
            "firefox" => self.firefox,
            _ => match canonical_id(id) {
                Some("chrome") => self.chrome,
                Some("arc") => self.arc,
                Some("brave") => self.brave,
                Some("edge") => self.edge,
                Some("vivaldi") => self.vivaldi,
                Some("safari") => self.safari,
                Some("firefox") => self.firefox,
                _ => false,
            },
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

const fn default_true() -> bool {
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

/// Persisted browser source switches. Missing, oversized, or corrupt files fall back to every browser on.
pub struct BrowserSourceStore {
    path: PathBuf,
    state: Mutex<EnabledBrowsers>,
    listeners: Mutex<Vec<Listener>>,
}

impl fmt::Debug for BrowserSourceStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrowserSourceStore")
            .field("path", &util::shorten_path(&self.path))
            .field("state", &self.snapshot())
            .finish_non_exhaustive()
    }
}

impl BrowserSourceStore {
    pub fn new(config_dir: impl AsRef<Path>) -> Self {
        let path = config_dir.as_ref().join(FILE_NAME);
        Self {
            state: Mutex::new(load_enabled(&path)),
            path,
            listeners: Mutex::new(Vec::new()),
        }
    }

    pub fn subscribe(&self, listener: Arc<dyn Fn() + Send + Sync>) {
        util::lock(&self.listeners).push(listener);
    }

    pub fn snapshot(&self) -> EnabledBrowsers {
        *util::lock(&self.state)
    }

    pub fn list(&self) -> Vec<BrowserSourceCard> {
        cards(self.snapshot())
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> anyhow::Result<Vec<BrowserSourceCard>> {
        let Some(canonical) = canonical_id(id) else {
            anyhow::bail!(
                "unknown browser source `{}`",
                util::truncate_chars_cow(id.trim(), 64)
            );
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
    if trimmed.is_empty() {
        return None;
    }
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
    let Ok(file) = std::fs::File::open(path) else {
        return EnabledBrowsers::all_on(0);
    };
    let mut bytes = Vec::new();
    let cap = (MAX_CONFIG_BYTES as u64) + 1;
    if file.take(cap).read_to_end(&mut bytes).is_err() || bytes.len() > MAX_CONFIG_BYTES {
        return EnabledBrowsers::all_on(0);
    }
    parse_enabled(&bytes).unwrap_or_else(|| EnabledBrowsers::all_on(0))
}

fn parse_enabled(bytes: &[u8]) -> Option<EnabledBrowsers> {
    let payload = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    let file = serde_json::from_slice::<BrowserSourceFile>(payload).ok()?;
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
