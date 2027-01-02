//! Pure-Rust interactive launcher engine compiled into WebAssembly for browser preview.
//!
//! Runs real `nucleo-matcher`, embedded `pinyin.bin`, `numbat`, `crown` hashes,
//! `qrcode`, WCAG 2.1 color contrast, Zsh-style query history & ghost autosuggestions,
//! Quick Notes (`note`/`notes`/`memo`) with interactive checklists & WebDAV sync,
//! Quick AI (`gpt`/`ai`), stacked context switcher rings, virtual filesystem browsing,
//! and stateful live OS controls with zero OS/network syscalls.

use std::collections::{HashMap, HashSet};

use crate::virtual_fs::{self, BreadcrumbPart, VirtualEntry};

mod actions;
mod ai;
mod casefmt;
mod catalog;
mod color;
mod context_query;
mod contrast;
mod controls;
mod footer;
mod global_query;
mod hashing;
pub mod history;
pub mod history_nav;
pub mod history_search;
mod jwt;
mod live_grep;
mod mode_pills;
mod notes;
pub mod notes_blocks;
mod numbat;
mod ops_query;
mod plugins;
mod qr;
mod state_query;
mod text_query;

pub use contrast::contrast_ratio_rgb;
pub use controls::truncate_chars;
pub use hashing::{base64_decode, base64_encode, digest_all};
pub use history::{QueryHistoryEntry, QueryHistoryStore};
pub use history_nav::{HistoryNavigator, accept_next_ghost_word};
pub use history_search::{HighlightedSpans, HistoryMatchTier, HistorySearchHit};
pub use mode_pills::ModePillInfo;
pub use notes::QuickNote;
pub use notes_blocks::{NotePreviewBlock, NoteStats, NoteTagStat, parse_note_markdown};
pub use numbat::evaluate_numbat;
pub use qr::{clean_url, render_qr_ascii};

use controls::web_search_item;

pub const DEMO_JWT: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyX3NwYXJrXzAxIiwibmFtZSI6IlNwYXJrIFByZXZpZXciLCJpc3MiOiJkcmFraS1hcHBzIiwicm9sZSI6ImRldmVsb3BlciIsImV4cCI6MTg5MzQ1NjAwMH0.demo_signature_only";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub icon_key: String,
    pub swatch_hex: String,
    pub primary_action: String,
    pub payload: String,
    pub copy_text: String,
    pub preview_title: String,
    pub preview_subtitle: String,
    pub preview_body: String,
    pub preview_path: String,
    pub control_kind: String, // "", "toggle", "choices"
    pub control_key: String,
    pub control_on: bool,
    pub control_value: String,
    pub choice_a: String,
    pub choice_b: String,
    pub choice_c: String,
    pub score: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FooterChip {
    pub key: String,
    pub vim_key: String,
    pub label: String,
    pub action: String,
    pub payload: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginToggle {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub category: String,
    pub description: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTriggerInfo {
    pub key: String,
    pub label: String,
    pub placeholder: String,
}

#[derive(Clone, Debug)]
pub struct SystemControls {
    pub dark_mode: bool,
    pub wifi: bool,
    pub muted: bool,
    pub volume: u8, // 0, 50, 100
    pub dock_autohide: bool,
    pub dock_position: String, // "Left" | "Bottom" | "Right"
    pub show_hidden_files: bool,
    pub show_extensions: bool,
    pub desktop_icons: bool,
    pub keep_awake: bool,
    pub vim_mode: bool,
}

impl Default for SystemControls {
    fn default() -> Self {
        Self {
            dark_mode: true,
            wifi: true,
            muted: false,
            volume: 50,
            dock_autohide: true,
            dock_position: "Bottom".to_string(),
            show_hidden_files: false,
            show_extensions: true,
            desktop_icons: true,
            keep_awake: false,
            vim_mode: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PreviewEngine {
    pub context_app: String, // "finder" | "browser" | "terminal" | "editor"
    pub active_tab_title: String,
    pub active_tab_url: String,
    pub controls: SystemControls,
    pub disabled_plugins: HashSet<String>,
    pub entries: Vec<VirtualEntry>,
    pub notes: Vec<QuickNote>,
    pub history: QueryHistoryStore,
    pub webdav_status: String,
    pub webdav_etag_rev: u32,
    pub active_ai_model: String,
    pub launch_counts: HashMap<String, u32>,
    pub clipboard_history: Vec<(String, String, String)>, // (title, value, source)
    pub updated_deps: HashSet<String>,
    pub stopped_containers: HashSet<String>,
    pub freed_ports: HashSet<u16>,
    pub active_k8s_ctx: String,
}

impl Default for PreviewEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl PreviewEngine {
    pub fn new() -> Self {
        Self {
            context_app: "finder".to_string(),
            active_tab_title: "draki-apps/spark — Fast GPUI Desktop Launcher".to_string(),
            active_tab_url: "https://github.com/draki-apps/spark?utm_source=preview&fbclid=demo123"
                .to_string(),
            controls: SystemControls::default(),
            disabled_plugins: HashSet::new(),
            entries: virtual_fs::initial_entries(),
            notes: notes::initial_notes(),
            history: QueryHistoryStore::seeded(),
            webdav_status: "synced".to_string(),
            webdav_etag_rev: 42,
            active_ai_model: "claude-sonnet-4.5".to_string(),
            launch_counts: HashMap::new(),
            clipboard_history: vec![
                (
                    "cargo build --target wasm32-unknown-unknown --profile wasm-release"
                        .to_string(),
                    "cargo build --target wasm32-unknown-unknown --profile wasm-release"
                        .to_string(),
                    "Ghostty · 1m ago".to_string(),
                ),
                (
                    "https://draki-apps.github.io/spark/".to_string(),
                    "https://draki-apps.github.io/spark/".to_string(),
                    "Arc · 4m ago".to_string(),
                ),
                (
                    "Image OCR · Error: connection refused on 127.0.0.1:8080".to_string(),
                    "Error: connection refused on 127.0.0.1:8080".to_string(),
                    "Screenshot OCR · 9m ago".to_string(),
                ),
                (
                    "#2B8CFF".to_string(),
                    "#2B8CFF".to_string(),
                    "Color Sampler · 18m ago (1Password/Bitwarden excluded)".to_string(),
                ),
            ],
            updated_deps: HashSet::new(),
            stopped_containers: HashSet::new(),
            freed_ports: HashSet::new(),
            active_k8s_ctx: "prod-us-east".to_string(),
        }
    }

    pub fn is_enabled(&self, plugin_id: &str) -> bool {
        !self.disabled_plugins.contains(plugin_id)
    }

    pub fn toggle_plugin(&mut self, plugin_id: &str) -> bool {
        if self.disabled_plugins.contains(plugin_id) {
            self.disabled_plugins.remove(plugin_id);
            true
        } else {
            self.disabled_plugins.insert(plugin_id.to_string());
            false
        }
    }

    pub fn search(&self, raw_query: &str) -> (Option<ActiveTriggerInfo>, Vec<PreviewItem>) {
        let (trigger, body) = self.parse_trigger(raw_query);
        let items = match trigger.as_ref().map(|t| t.key.as_str()) {
            Some("calc") => self.query_calc(&body),
            Some("note" | "notes" | "memo") => self.query_notes(&body),
            Some("gpt" | "ai") => self.query_ai(&body),
            Some("rg") => self.query_live_grep(&body),
            Some("files") => self.query_files(&body),
            Some("hash") => self.query_hash(&body),
            Some("color") => self.query_color(&body, true),
            Some("case") => self.query_case(&body),
            Some("qr") => self.query_qr(&body),
            Some("tab") => self.query_browser_tabs(&body),
            Some("clip") => self.query_clipper(&body),
            Some("otp") => self.query_totp(&body),
            Some("jwt") => self.query_jwt(&body),
            Some("sys") => self.query_system_controls(&body),
            Some("dk") => self.query_docker(&body),
            Some("k8s") => self.query_k8s(&body),
            Some("port") => self.query_ports(&body),
            Some("ssh") => self.query_ssh(&body),
            Some("cb") => self.query_clipboard(&body),
            Some("crate") => self.query_crates(&body),
            Some("zip") => self.query_zip(&body),
            Some("gg") => vec![web_search_item("Google", "gg", &body)],
            Some("gh") => vec![web_search_item("GitHub", "gh", &body)],
            _ => self.query_global(&body),
        };
        (trigger, items)
    }

    pub fn breadcrumbs_for_item(&self, item: Option<&PreviewItem>) -> Vec<BreadcrumbPart> {
        let Some(item) = item else {
            return Vec::new();
        };
        if item.preview_path.is_empty() {
            return Vec::new();
        }
        virtual_fs::breadcrumbs_for(&item.preview_path)
    }
}
