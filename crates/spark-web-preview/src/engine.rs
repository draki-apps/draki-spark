//! Pure-Rust interactive launcher engine compiled into WebAssembly for browser preview.
//!
//! Runs real `nucleo-matcher`, embedded `pinyin.bin`, `numbat`, `crown` hashes,
//! `qrcode`, color/case/JWT decoders, virtual filesystem browsing, context providers,
//! and stateful live OS controls with zero OS/network syscalls.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use crown::core::Update;
use crown::hash::{Blake2b256, Hash as DigestHash, Sha256, Sha512, Sm3};
use crown::hazmat::hash::Sha1;
use crown::legacy::hash::md5::Md5;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use numbat::resolver::CodeSource;
use numbat::{FormatOptions, InterpreterResult};
use qrcode::{Color as QrColor, QrCode};

use crate::pinyin;
use crate::virtual_fs::{self, BreadcrumbPart, VirtualEntry};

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
                    "Color Sampler · 18m ago".to_string(),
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

    pub fn plugin_list(&self) -> Vec<PluginToggle> {
        let specs = [
            (
                "calc",
                "Numbat Calculator",
                "=",
                "Core",
                "Math, units & conversions (e.g. 100 km to mi)",
            ),
            (
                "files",
                "File Browser & Preview",
                "~",
                "Core",
                "Browse paths, breadcrumbs & ZIP inspection",
            ),
            (
                "clipboard",
                "Clipboard & OCR History",
                "cb",
                "Core",
                "Text + screenshot OCR history search",
            ),
            (
                "color",
                "Color Converter",
                "color",
                "Developer",
                "HEX, RGB, HSL, OKLCH & named CSS swatches",
            ),
            (
                "hash",
                "Hash & Base64 (Crown)",
                "hash",
                "Developer",
                "SHA-256, MD5, SHA-1, SHA-512, BLAKE2b, SM3 & Base64",
            ),
            (
                "case",
                "Case Converter",
                "case",
                "Developer",
                "camelCase, snake_case, kebab-case, PascalCase",
            ),
            (
                "jwt",
                "JWT & Cert Inspector",
                "jwt",
                "Security",
                "Offline JWT decode & X.509 certificate summary",
            ),
            (
                "qr",
                "QR Code Generator",
                "qr",
                "Utilities",
                "Pure-Rust QR matrix synced to active browser tab",
            ),
            (
                "tabs",
                "Browser Tabs",
                "tab",
                "Browser",
                "Search & focus live tabs across running browsers",
            ),
            (
                "clipper",
                "Clean URL & Clipper",
                "clip",
                "Browser",
                "Strip utm_*/fbclid trackers & clip Markdown",
            ),
            (
                "totp",
                "TOTP Vault & Secrets",
                "otp",
                "Security",
                "Encrypted 2FA codes auto-matched to active site",
            ),
            (
                "system",
                "Live OS Controls",
                "sys",
                "System",
                "Dark Mode, Wi-Fi, Audio, Dock & Keep Awake inline",
            ),
            (
                "docker",
                "Docker & Kubernetes",
                "dk",
                "DevOps",
                "Containers, K8s contexts, ports & SSH hosts",
            ),
            (
                "packages",
                "Crates & npm Updater",
                "crate",
                "Developer",
                "Inspect Cargo.toml / package.json & 1-click update",
            ),
        ];
        specs
            .into_iter()
            .map(|(id, name, trigger, category, description)| PluginToggle {
                id: id.to_string(),
                name: name.to_string(),
                trigger: trigger.to_string(),
                category: category.to_string(),
                description: description.to_string(),
                enabled: self.is_enabled(id),
            })
            .collect()
    }

    pub fn parse_trigger(&self, raw_query: &str) -> (Option<ActiveTriggerInfo>, String) {
        let trimmed_start = raw_query.trim_start();
        if trimmed_start.starts_with('/') || trimmed_start.starts_with('~') {
            return (
                Some(ActiveTriggerInfo {
                    key: "files".to_string(),
                    label: "Files".to_string(),
                    placeholder: "Browse folders & preview files...".to_string(),
                }),
                trimmed_start.to_string(),
            );
        }

        let triggers: &[(&str, &str, &str, &str)] = &[
            ("hash", "hash", "Hash & B64", "Text or Base64 to digest..."),
            (
                "color",
                "color",
                "Color",
                "Enter #hex, 0xfff, white, rgb(...)",
            ),
            ("case", "case", "Case", "Type identifier to transform..."),
            ("qr", "qr", "QR Code", "Text or leave blank for active tab"),
            ("tab", "tabs", "Browser Tabs", "Filter open browser tabs..."),
            (
                "clip",
                "clipper",
                "Web Clipper",
                "Paste URL or clean active tab",
            ),
            ("otp", "totp", "2FA Vault", "Filter TOTP accounts..."),
            (
                "jwt",
                "jwt",
                "JWT & Cert",
                "Paste JWT token or inspect cert",
            ),
            ("sys", "system", "System", "Toggle macOS / OS controls..."),
            ("dk", "docker", "Docker", "Filter containers & images..."),
            (
                "k8s",
                "docker",
                "Kubernetes",
                "Switch context or forward port",
            ),
            ("port", "docker", "Ports", "Search listening TCP ports..."),
            ("ssh", "docker", "SSH", "Connect to ~/.ssh/config host..."),
            (
                "cb",
                "clipboard",
                "Clipboard",
                "Search clipboard & OCR history...",
            ),
            (
                "crate",
                "packages",
                "Crates",
                "Inspect Cargo.toml or search crates.io",
            ),
            ("zip", "files", "Archive", "Compress selected files..."),
            ("gg", "core", "Google", "Search Google..."),
            ("gh", "core", "GitHub", "Search repositories & issues..."),
        ];

        for &(prefix, plugin_id, label, placeholder) in triggers {
            if plugin_id != "core" && !self.is_enabled(plugin_id) {
                continue;
            }
            if let Some(rest) = strip_trigger(trimmed_start, prefix) {
                return (
                    Some(ActiveTriggerInfo {
                        key: prefix.to_string(),
                        label: label.to_string(),
                        placeholder: placeholder.to_string(),
                    }),
                    rest.to_string(),
                );
            }
        }
        (None, trimmed_start.to_string())
    }

    pub fn search(&self, raw_query: &str) -> (Option<ActiveTriggerInfo>, Vec<PreviewItem>) {
        let (trigger, body) = self.parse_trigger(raw_query);
        let items = match trigger.as_ref().map(|t| t.key.as_str()) {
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

    pub fn footer_chips(&self, item: Option<&PreviewItem>) -> Vec<FooterChip> {
        let Some(item) = item else {
            return Vec::new();
        };
        if !item.preview_path.is_empty() {
            let is_dir = item.icon_key == "folder";
            let mut chips = vec![
                FooterChip {
                    key: "Alt+1".to_string(),
                    vim_key: "A".to_string(),
                    label: "Reveal".to_string(),
                    action: "toast".to_string(),
                    payload: format!("Revealed {} in Finder", item.preview_path),
                },
                FooterChip {
                    key: "Alt+2".to_string(),
                    vim_key: "S".to_string(),
                    label: "VS Code".to_string(),
                    action: "toast".to_string(),
                    payload: format!("Opened {} in VS Code", item.preview_path),
                },
                FooterChip {
                    key: "Alt+3".to_string(),
                    vim_key: "D".to_string(),
                    label: "Copy Path".to_string(),
                    action: "copy".to_string(),
                    payload: item.preview_path.clone(),
                },
                FooterChip {
                    key: "Alt+4".to_string(),
                    vim_key: "F".to_string(),
                    label: if is_dir { "Terminal" } else { "Hash" }.to_string(),
                    action: "preset".to_string(),
                    payload: if is_dir {
                        "ssh ".to_string()
                    } else {
                        format!("hash {}", item.title)
                    },
                },
                FooterChip {
                    key: "Alt+5".to_string(),
                    vim_key: "G".to_string(),
                    label: "ZIP".to_string(),
                    action: "preset".to_string(),
                    payload: "zip ".to_string(),
                },
            ];
            chips.truncate(5);
            return chips;
        }

        let mut chips = vec![FooterChip {
            key: "Alt+1".to_string(),
            vim_key: "A".to_string(),
            label: "Copy".to_string(),
            action: "copy".to_string(),
            payload: item.copy_text.clone(),
        }];
        if item.primary_action == "complete" {
            chips.push(FooterChip {
                key: "Alt+2".to_string(),
                vim_key: "S".to_string(),
                label: "Enter Plugin".to_string(),
                action: "complete".to_string(),
                payload: item.payload.clone(),
            });
        } else {
            chips.push(FooterChip {
                key: "Alt+2".to_string(),
                vim_key: "S".to_string(),
                label: "QR Code".to_string(),
                action: "preset".to_string(),
                payload: format!("qr {}", item.copy_text),
            });
        }
        chips.push(FooterChip {
            key: "Alt+3".to_string(),
            vim_key: "D".to_string(),
            label: "Hash".to_string(),
            action: "preset".to_string(),
            payload: format!("hash {}", item.copy_text),
        });
        chips
    }

    pub fn apply_control(&mut self, key: &str, value: Option<&str>) -> String {
        match key {
            "dark_mode" => {
                self.controls.dark_mode = !self.controls.dark_mode;
                format!(
                    "Appearance switched to {}",
                    if self.controls.dark_mode {
                        "Dark Mode"
                    } else {
                        "Light Mode"
                    }
                )
            }
            "wifi" => {
                self.controls.wifi = !self.controls.wifi;
                format!("Wi-Fi {}", on_off(self.controls.wifi))
            }
            "muted" => {
                self.controls.muted = !self.controls.muted;
                format!(
                    "Audio {}",
                    if self.controls.muted {
                        "Muted"
                    } else {
                        "Unmuted"
                    }
                )
            }
            "volume" => {
                let next = match value {
                    Some("0%") => 0,
                    Some("50%") => 50,
                    Some("100%") => 100,
                    _ => match self.controls.volume {
                        0 => 50,
                        50 => 100,
                        _ => 0,
                    },
                };
                self.controls.volume = next;
                self.controls.muted = next == 0;
                format!("Output Volume set to {next}%")
            }
            "dock_autohide" => {
                self.controls.dock_autohide = !self.controls.dock_autohide;
                format!("Dock Auto-Hide {}", on_off(self.controls.dock_autohide))
            }
            "dock_position" => {
                let next = match value {
                    Some(v @ ("Left" | "Bottom" | "Right")) => v.to_string(),
                    _ => match self.controls.dock_position.as_str() {
                        "Left" => "Bottom".to_string(),
                        "Bottom" => "Right".to_string(),
                        _ => "Left".to_string(),
                    },
                };
                self.controls.dock_position = next.clone();
                format!("Dock Position set to {next}")
            }
            "hidden_files" => {
                self.controls.show_hidden_files = !self.controls.show_hidden_files;
                format!(
                    "Finder Hidden Files {}",
                    on_off(self.controls.show_hidden_files)
                )
            }
            "extensions" => {
                self.controls.show_extensions = !self.controls.show_extensions;
                format!("File Extensions {}", on_off(self.controls.show_extensions))
            }
            "desktop_icons" => {
                self.controls.desktop_icons = !self.controls.desktop_icons;
                format!("Desktop Icons {}", on_off(self.controls.desktop_icons))
            }
            "keep_awake" => {
                self.controls.keep_awake = !self.controls.keep_awake;
                format!(
                    "Keep Awake (caffeinate) {}",
                    on_off(self.controls.keep_awake)
                )
            }
            "vim_mode" => {
                self.controls.vim_mode = !self.controls.vim_mode;
                format!("Vim / Leap Mode {}", on_off(self.controls.vim_mode))
            }
            _ => "Control updated".to_string(),
        }
    }

    pub fn execute_custom(&mut self, action: &str, payload: &str) -> String {
        match action {
            "update_dep" => {
                self.updated_deps.insert(payload.to_string());
                format!("Updated {payload} in ~/projects/spark/Cargo.toml")
            }
            "docker_toggle" => {
                if self.stopped_containers.contains(payload) {
                    self.stopped_containers.remove(payload);
                    format!("Started container {payload}")
                } else {
                    self.stopped_containers.insert(payload.to_string());
                    format!("Stopped container {payload}")
                }
            }
            "k8s_ctx" => {
                self.active_k8s_ctx = payload.to_string();
                format!("Switched kubectl context to {payload}")
            }
            "kill_port" => {
                if let Ok(port) = payload.parse::<u16>() {
                    self.freed_ports.insert(port);
                    return format!("Freed TCP :{port} via SIGTERM");
                }
                format!("Freed {payload}")
            }
            "zip_compress" => {
                let archive_path = "~/projects/spark/Cargo.toml.zip".to_string();
                if !self.entries.iter().any(|e| e.path == archive_path) {
                    self.entries.push(VirtualEntry {
                        path: archive_path.clone(),
                        parent: "~/projects/spark".to_string(),
                        name: "Cargo.toml.zip".to_string(),
                        is_dir: false,
                        size_label: "1.9 KB".to_string(),
                        kind_label: "ZIP Archive · Created".to_string(),
                        icon_key: "archive".to_string(),
                        preview_title: "Cargo.toml.zip".to_string(),
                        preview_subtitle: "Encrypted ZIP Archive · 1.9 KB".to_string(),
                        preview_body:
                            "Created in ~/projects/spark/Cargo.toml.zip\n\n  [file] Cargo.toml  4.1 KB -> 1.9 KB (54% saved)"
                                .to_string(),
                    });
                }
                format!("Compressed to {archive_path}")
            }
            _ => format!("Executed: {payload}"),
        }
    }

    fn query_global(&self, query: &str) -> Vec<PreviewItem> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.empty_state_items();
        }

        let mut results: Vec<PreviewItem> = Vec::new();

        // 1. Live Numbat calculator & unit conversion
        if self.is_enabled("calc")
            && let Some(calc_item) = evaluate_numbat(trimmed)
        {
            results.push(calc_item);
        }

        // 2. Direct JWT paste detection
        if self.is_enabled("jwt") && looks_like_jwt(trimmed) {
            results.extend(decode_jwt_items(trimmed));
        }

        // 3. Direct color detection (#hex, 0xhex, white/gray/coral, rgb(...), hsl(...))
        if self.is_enabled("color")
            && let Some(parsed) = parse_color(trimmed, false)
        {
            results.extend(color_items(&parsed, 9_100));
        }

        // 4. Direct hash / base64 shorthand (sha256 ..., md5 ..., b64 ...)
        if self.is_enabled("hash") {
            let lower = trimmed.to_ascii_lowercase();
            if lower.starts_with("sha256 ")
                || lower.starts_with("md5 ")
                || lower.starts_with("sm3 ")
                || lower.starts_with("b64 ")
            {
                results.extend(self.query_hash(trimmed));
            }
        }

        // 5. Direct plugin keyword entry (Press Enter to enter plugin!)
        let lower = trimmed.to_ascii_lowercase();
        let plugin_entries = [
            (
                "color",
                "color",
                "Color Converter",
                "palette",
                "Enter #hex, 0xfff, white, rgb(...)",
            ),
            (
                "hash",
                "hash",
                "Hash & Base64 (Crown)",
                "hash",
                "SHA-256, MD5, SHA-1, BLAKE2b, SM3 & Base64",
            ),
            (
                "case",
                "case",
                "Case Converter",
                "text-aa",
                "camelCase, snake_case, kebab-case, PascalCase",
            ),
            (
                "qr",
                "qr",
                "QR Code Generator",
                "qrcode",
                "Generate QR matrix for text or active browser tab",
            ),
            (
                "tab",
                "tabs",
                "Browser Tabs",
                "browser",
                "Search & switch open browser tabs",
            ),
            (
                "clip",
                "clipper",
                "Clean URL & Markdown Clipper",
                "link",
                "Strip tracker query params & copy Markdown",
            ),
            (
                "otp",
                "totp",
                "TOTP 2FA Vault",
                "shield",
                "Live 6-digit TOTP codes matched to active browser site",
            ),
            (
                "jwt",
                "jwt",
                "JWT & X.509 Inspector",
                "certificate",
                "Decode JWT tokens & inspect TLS certificates offline",
            ),
            (
                "sys",
                "system",
                "System Live Controls",
                "sliders",
                "Dark Mode, Wi-Fi, Audio, Dock & Keep Awake inline",
            ),
            (
                "dk",
                "docker",
                "Docker Containers & Images",
                "docker",
                "Start/stop containers & exec shell",
            ),
            (
                "k8s",
                "docker",
                "Kubernetes Contexts & Ports",
                "kubernetes",
                "Switch cluster contexts & port-forward",
            ),
            (
                "port",
                "docker",
                "Port Killer",
                "network",
                "Inspect listening TCP ports & free port",
            ),
            (
                "ssh",
                "docker",
                "SSH Quick Connect",
                "terminal",
                "Connect to hosts from ~/.ssh/config",
            ),
            (
                "cb",
                "clipboard",
                "Clipboard & OCR History",
                "clipboard",
                "Search recent text & screenshot OCR clips",
            ),
            (
                "crate",
                "packages",
                "Crates & Cargo.toml Updater",
                "package",
                "Check outdated dependencies & update in place",
            ),
            (
                "zip",
                "files",
                "ZIP Archive & Encrypt",
                "archive",
                "Compress selected files with ZIP-bomb safe extraction",
            ),
        ];
        for (trig, pid, name, icon, desc) in plugin_entries {
            if !self.is_enabled(pid) {
                continue;
            }
            if trig.starts_with(&lower) || name.to_ascii_lowercase().contains(&lower) {
                let exact = trig == lower;
                results.push(PreviewItem {
                    id: format!("plugin-entry:{trig}"),
                    title: name.to_string(),
                    subtitle: format!("Press Enter to enter `{trig} ` · {desc}"),
                    badge: format!("{trig} ->"),
                    icon_key: icon.to_string(),
                    swatch_hex: String::new(),
                    primary_action: "complete".to_string(),
                    payload: format!("{trig} "),
                    copy_text: format!("{trig} "),
                    preview_title: name.to_string(),
                    preview_subtitle: format!("Trigger: `{trig} `"),
                    preview_body: format!(
                        "{name}\n\n{desc}\n\nPress Enter to complete `{trig} ` and filter interactively."
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: if exact { 9_400 } else { 5_400 },
                });
            }
        }

        // 6. Inline OS controls matching keywords (dark, light, wifi, mute, dock, awake)
        if self.is_enabled("system") {
            for item in self.query_system_controls(trimmed) {
                if item.score >= 4_500 {
                    results.push(item);
                }
            }
        }

        // 7. Fuzzy + Pinyin catalog (Apps, Virtual Files, Quick Actions)
        let mut matcher = Matcher::new(Config::DEFAULT);
        let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();

        for entry in self.catalog_items() {
            let CatalogEntry {
                id,
                title,
                han_alias,
                subtitle,
                badge,
                icon_key,
                preview_body,
                path,
            } = entry;
            let haystack = format!("{title} {subtitle} {han_alias}");
            let fuzzy = pattern
                .score(Utf32Str::new(&haystack, &mut buf), &mut matcher)
                .map(i64::from);
            let py = pinyin::match_pinyin_score(&han_alias, trimmed);
            let best = match (fuzzy, py) {
                (Some(f), Some(p)) => Some(f.max(p)),
                (Some(f), None) => Some(f),
                (None, Some(p)) => Some(p),
                (None, None) => None,
            };
            if let Some(score) = best {
                results.push(PreviewItem {
                    id,
                    title: title.clone(),
                    subtitle,
                    badge,
                    icon_key,
                    swatch_hex: String::new(),
                    primary_action: if path.is_empty() {
                        "toast".to_string()
                    } else {
                        "open_path".to_string()
                    },
                    payload: if path.is_empty() {
                        format!("Launched {title}")
                    } else {
                        path.clone()
                    },
                    copy_text: if path.is_empty() {
                        title.clone()
                    } else {
                        path.clone()
                    },
                    preview_title: title,
                    preview_subtitle: if path.is_empty() {
                        "Application / Workspace".to_string()
                    } else {
                        path.clone()
                    },
                    preview_body,
                    preview_path: path,
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: score + 1_200,
                });
            }
        }

        results.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
        results.truncate(12);

        if results.is_empty() {
            results.push(web_search_item("Google", "gg", trimmed));
            results.push(web_search_item("GitHub", "gh", trimmed));
        }
        results
    }

    fn empty_state_items(&self) -> Vec<PreviewItem> {
        let mut items = Vec::new();
        match self.context_app.as_str() {
            "browser" => {
                if self.is_enabled("totp") {
                    items.push(PreviewItem {
                        id: "ctx:totp".to_string(),
                        title: "GitHub · 482 917".to_string(),
                        subtitle: "TOTP Vault · Matched to github.com/draki-apps/spark".to_string(),
                        badge: "Current Site · 24s".to_string(),
                        icon_key: "shield".to_string(),
                        swatch_hex: String::new(),
                        primary_action: "copy".to_string(),
                        payload: "482917".to_string(),
                        copy_text: "482917".to_string(),
                        preview_title: "GitHub 2FA (TOTP)".to_string(),
                        preview_subtitle: "Auto-matched via Browser Context Provider".to_string(),
                        preview_body: "Account: developer@github.com\nIssuer:  GitHub\nCode:    482 917\nWindow:  24s remaining (SHA-1 · 30s)\nVault:   Argon2id + AES-256-GCM (Touch ID unlocked)".to_string(),
                        preview_path: String::new(),
                        control_kind: String::new(),
                        control_key: String::new(),
                        control_on: false,
                        control_value: String::new(),
                        choice_a: String::new(),
                        choice_b: String::new(),
                        choice_c: String::new(),
                        score: 9_800,
                    });
                }
                if self.is_enabled("qr") {
                    items.extend(self.query_qr(""));
                }
                if self.is_enabled("clipper") {
                    items.push(PreviewItem {
                        id: "ctx:clip".to_string(),
                        title: "Copy Clean URL (stripped utm_source, fbclid)".to_string(),
                        subtitle: clean_url(&self.active_tab_url),
                        badge: "Web Clipper".to_string(),
                        icon_key: "link".to_string(),
                        swatch_hex: String::new(),
                        primary_action: "copy".to_string(),
                        payload: clean_url(&self.active_tab_url),
                        copy_text: clean_url(&self.active_tab_url),
                        preview_title: "Clean URL & Markdown Clipper".to_string(),
                        preview_subtitle: "Removed 2 tracking parameters".to_string(),
                        preview_body: format!(
                            "Original:\n  {}\n\nClean URL:\n  {}\n\nMarkdown Link:\n  [{}]({})",
                            self.active_tab_url,
                            clean_url(&self.active_tab_url),
                            self.active_tab_title,
                            clean_url(&self.active_tab_url)
                        ),
                        preview_path: String::new(),
                        control_kind: String::new(),
                        control_key: String::new(),
                        control_on: false,
                        control_value: String::new(),
                        choice_a: String::new(),
                        choice_b: String::new(),
                        choice_c: String::new(),
                        score: 9_400,
                    });
                }
                if self.is_enabled("tabs") {
                    items.extend(self.query_browser_tabs("").into_iter().take(2));
                }
            }
            "terminal" => {
                if self.is_enabled("docker") {
                    items.extend(self.query_ports("").into_iter().take(2));
                    items.extend(self.query_docker("").into_iter().take(2));
                    items.extend(self.query_ssh("").into_iter().take(2));
                }
            }
            "editor" => {
                if self.is_enabled("packages") {
                    items.extend(self.query_crates("").into_iter().take(3));
                }
                if self.is_enabled("files") {
                    items.extend(self.query_files("~/projects/spark/").into_iter().take(3));
                }
            }
            _ => {
                // Finder context: highlight selected workspace files + smart actions
                if self.is_enabled("files") {
                    items.extend(self.query_files("~/projects/spark/").into_iter().take(4));
                }
                if self.is_enabled("hash") {
                    items.push(PreviewItem {
                        id: "ctx:hash-cargo".to_string(),
                        title: "SHA-256 · Cargo.toml (4.1 KB)".to_string(),
                        subtitle: "Auto-hashed (< 16 MiB) via Crown streaming engine".to_string(),
                        badge: "Hash".to_string(),
                        icon_key: "hash".to_string(),
                        swatch_hex: String::new(),
                        primary_action: "complete".to_string(),
                        payload: "hash spark".to_string(),
                        copy_text: digest_all(b"draki-spark v0.1.1").0,
                        preview_title: "Cargo.toml Checksums".to_string(),
                        preview_subtitle: "Crown Single-Pass Stream · 4.1 KB".to_string(),
                        preview_body: format_digests("Cargo.toml", b"draki-spark v0.1.1"),
                        preview_path: "~/projects/spark/Cargo.toml".to_string(),
                        control_kind: String::new(),
                        control_key: String::new(),
                        control_on: false,
                        control_value: String::new(),
                        choice_a: String::new(),
                        choice_b: String::new(),
                        choice_c: String::new(),
                        score: 8_200,
                    });
                }
                if self.is_enabled("files") {
                    items.extend(self.query_zip("").into_iter().take(1));
                }
            }
        }

        if self.is_enabled("system") {
            items.extend(self.query_system_controls("").into_iter().take(2));
        }
        items.truncate(8);
        items
    }

    fn query_files(&self, raw: &str) -> Vec<PreviewItem> {
        let (dir_path, leaf) = virtual_fs::normalize_browse_query(raw);
        let lower_leaf = leaf.to_ascii_lowercase();
        let mut matches: Vec<&VirtualEntry> = self
            .entries
            .iter()
            .filter(|e| {
                e.parent == dir_path
                    && (lower_leaf.is_empty() || e.name.to_ascii_lowercase().contains(&lower_leaf))
            })
            .collect();
        matches.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        matches
            .into_iter()
            .enumerate()
            .map(|(idx, e)| PreviewItem {
                id: format!("fs:{}", e.path),
                title: e.name.clone(),
                subtitle: format!("{} · {}", e.kind_label, e.size_label),
                badge: if e.is_dir {
                    "Folder".to_string()
                } else {
                    e.size_label.clone()
                },
                icon_key: e.icon_key.clone(),
                swatch_hex: String::new(),
                primary_action: if e.is_dir {
                    "open_dir".to_string()
                } else {
                    "toast".to_string()
                },
                payload: if e.is_dir {
                    format!("{}/", e.path)
                } else {
                    format!("Opened {}", e.path)
                },
                copy_text: e.path.clone(),
                preview_title: e.preview_title.clone(),
                preview_subtitle: e.preview_subtitle.clone(),
                preview_body: e.preview_body.clone(),
                preview_path: e.path.clone(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_000 - (idx as i64 * 10),
            })
            .collect()
    }

    fn query_hash(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let (mode, input) = if let Some(rest) = strip_prefix_ci(trimmed, "b64 ") {
            ("b64", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "sha256 ") {
            ("sha256", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "md5 ") {
            ("md5", rest.trim())
        } else if let Some(rest) = strip_prefix_ci(trimmed, "sm3 ") {
            ("sm3", rest.trim())
        } else {
            ("all", trimmed)
        };

        let sample = if input.is_empty() { "spark" } else { input };
        let (sha256, md5, sha1, sha512, blake2b, sm3) = digest_all(sample.as_bytes());
        let b64_enc = base64_encode(sample.as_bytes());
        let b64_dec = base64_decode(sample).and_then(|b| String::from_utf8(b).ok());

        let preview = format_digests(sample, sample.as_bytes());
        let mut out = Vec::new();
        if mode == "b64" {
            if let Some(decoded) = b64_dec {
                out.push(hash_row(
                    "hash:b64dec",
                    &decoded,
                    "Base64 Decoded UTF-8",
                    "Decode",
                    &decoded,
                    &preview,
                    9_800,
                ));
            }
            out.push(hash_row(
                "hash:b64enc",
                &b64_enc,
                &format!("Base64 Encoded of \"{sample}\""),
                "Base64",
                &b64_enc,
                &preview,
                9_600,
            ));
            return out;
        }

        let rows = [
            ("sha256", "SHA-256", sha256),
            ("md5", "MD5", md5),
            ("sm3", "SM3", sm3),
            ("blake2b", "BLAKE2b-256", blake2b),
            ("sha1", "SHA-1", sha1),
            ("sha512", "SHA-512", sha512),
        ];
        for (idx, (key, label, digest)) in rows.into_iter().enumerate() {
            if mode != "all" && mode != key {
                continue;
            }
            out.push(hash_row(
                &format!("hash:{key}"),
                &digest,
                &format!("{label} of \"{sample}\""),
                label,
                &digest,
                &preview,
                9_500 - (idx as i64 * 20),
            ));
        }
        out.push(hash_row(
            "hash:b64",
            &b64_enc,
            &format!("Base64 of \"{sample}\""),
            "Base64",
            &b64_enc,
            &preview,
            8_900,
        ));
        out
    }

    fn query_color(&self, body: &str, allow_bare: bool) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let target = if trimmed.is_empty() {
            "#2B8CFF"
        } else {
            trimmed
        };
        if let Some(parsed) = parse_color(target, allow_bare) {
            return color_items(&parsed, 9_500);
        }
        vec![PreviewItem {
            id: "color:hint".to_string(),
            title: "Try #2b8cff, 0xfff, white, coral, or rgb(99, 102, 241)".to_string(),
            subtitle: "Supports HEX, 0x, CSS named colors, RGB, and HSL".to_string(),
            badge: "Color".to_string(),
            icon_key: "palette".to_string(),
            swatch_hex: "#2B8CFF".to_string(),
            primary_action: "preset".to_string(),
            payload: "color #2b8cff".to_string(),
            copy_text: "#2B8CFF".to_string(),
            preview_title: "Color Converter".to_string(),
            preview_subtitle: "Live swatch & format conversions".to_string(),
            preview_body: "Supported inputs:\n  #2b8cff   #fff   0xff6b35\n  white   gray   coral   indigo   emerald\n  rgb(43, 140, 255)   hsl(212, 100%, 58%)".to_string(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 8_000,
        }]
    }

    fn query_case(&self, body: &str) -> Vec<PreviewItem> {
        let input = if body.trim().is_empty() {
            "sparkWebPreview"
        } else {
            body.trim()
        };
        let words = split_words(input);
        let camel = to_camel(&words);
        let pascal = to_pascal(&words);
        let snake = words.join("_");
        let kebab = words.join("-");
        let constant = words
            .iter()
            .map(|w| w.to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("_");
        let title = words
            .iter()
            .map(|w| capitalize(w))
            .collect::<Vec<_>>()
            .join(" ");
        let preview = format!(
            "Input: \"{input}\"\n\ncamelCase:     {camel}\nPascalCase:    {pascal}\nsnake_case:    {snake}\nkebab-case:    {kebab}\nCONSTANT_CASE: {constant}\nTitle Case:    {title}"
        );
        [
            ("camelCase", camel),
            ("snake_case", snake),
            ("kebab-case", kebab),
            ("PascalCase", pascal),
            ("CONSTANT_CASE", constant),
            ("Title Case", title),
        ]
        .into_iter()
        .enumerate()
        .map(|(idx, (label, val))| PreviewItem {
            id: format!("case:{label}"),
            title: val.clone(),
            subtitle: format!("{label} · Press Enter to copy"),
            badge: label.to_string(),
            icon_key: "text-aa".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: val.clone(),
            copy_text: val,
            preview_title: "Case Converter".to_string(),
            preview_subtitle: format!("Transformed \"{input}\""),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_500 - (idx as i64 * 10),
        })
        .collect()
    }

    fn query_qr(&self, body: &str) -> Vec<PreviewItem> {
        let trimmed = body.trim();
        let (target, source_label) = if trimmed.is_empty() {
            (
                clean_url(&self.active_tab_url),
                "Active Browser Tab (Auto-Synced)",
            )
        } else {
            (trimmed.to_string(), "Custom Text / URL")
        };
        let matrix = render_qr_ascii(&target);
        vec![PreviewItem {
            id: "qr:live".to_string(),
            title: format!("QR Code · {target}"),
            subtitle: format!("{source_label} · Pure-Rust qrcode engine"),
            badge: "QR".to_string(),
            icon_key: "qrcode".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: target.clone(),
            copy_text: target.clone(),
            preview_title: "QR Code Preview".to_string(),
            preview_subtitle: format!("{} bytes · Pure-Rust QR Matrix", target.len()),
            preview_body: format!("{matrix}\n\nPayload: {target}"),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_600,
        }]
    }

    fn query_browser_tabs(&self, body: &str) -> Vec<PreviewItem> {
        let tabs = [
            (
                "Arc",
                self.active_tab_title.as_str(),
                self.active_tab_url.as_str(),
                true,
            ),
            (
                "Arc",
                "Draki Documentation — GPUI 0.3 WebAssembly Deployment",
                "https://draki-apps.github.io/draki/docs/distribute/wasm-deployment/",
                false,
            ),
            (
                "Chrome",
                "Spark v0.1.1 Release — GitHub Releases",
                "https://github.com/draki-apps/spark/releases/tag/v0.1.1",
                false,
            ),
            (
                "Safari",
                "Rust crates.io — nucleo-matcher & numbat",
                "https://crates.io/crates/nucleo-matcher",
                false,
            ),
        ];
        let q = body.trim().to_ascii_lowercase();
        tabs.into_iter()
            .enumerate()
            .filter(|(_, (b, t, u, _))| {
                q.is_empty()
                    || b.to_ascii_lowercase().contains(&q)
                    || t.to_ascii_lowercase().contains(&q)
                    || u.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, (browser, title, url, active))| PreviewItem {
                id: format!("tab:{idx}"),
                title: title.to_string(),
                subtitle: format!("{browser} · {url}"),
                badge: if active {
                    "Active".to_string()
                } else {
                    browser.to_string()
                },
                icon_key: "browser".to_string(),
                swatch_hex: String::new(),
                primary_action: "toast".to_string(),
                payload: format!("Switched focus to {browser}: {title}"),
                copy_text: url.to_string(),
                preview_title: title.to_string(),
                preview_subtitle: format!("{browser} Tab"),
                preview_body: format!(
                    "Browser: {browser}\nURL:     {url}\nClean:   {}\n\nActions:\n  Enter   Focus tab window\n  Alt+1   Copy URL\n  Alt+2   Generate QR Code",
                    clean_url(url)
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: if active { 9_800 } else { 9_200 - (idx as i64 * 20) },
            })
            .collect()
    }

    fn query_clipper(&self, body: &str) -> Vec<PreviewItem> {
        let raw_url = if body.trim().is_empty() {
            self.active_tab_url.as_str()
        } else {
            body.trim()
        };
        let cleaned = clean_url(raw_url);
        let md_link = format!("[{}]({cleaned})", self.active_tab_title);
        vec![
            PreviewItem {
                id: "clip:clean".to_string(),
                title: cleaned.clone(),
                subtitle: "Copy Clean URL (tracker params removed)".to_string(),
                badge: "Clean URL".to_string(),
                icon_key: "link".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: cleaned.clone(),
                copy_text: cleaned.clone(),
                preview_title: "Clean URL".to_string(),
                preview_subtitle: "Stripped utm_*, fbclid, spm, vd_source".to_string(),
                preview_body: format!("Before:\n  {raw_url}\n\nAfter:\n  {cleaned}"),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_600,
            },
            PreviewItem {
                id: "clip:md".to_string(),
                title: "Copy Markdown Link".to_string(),
                subtitle: md_link.clone(),
                badge: "Markdown".to_string(),
                icon_key: "file-text".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: md_link.clone(),
                copy_text: md_link,
                preview_title: "Markdown Clip".to_string(),
                preview_subtitle: "Ready to paste into notes or docs".to_string(),
                preview_body: format!(
                    "# {}\n\nSource: {cleaned}\n\nFast, minimalist Spotlight-class desktop launcher built with Draki and native GPUI.",
                    self.active_tab_title
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_300,
            },
        ]
    }

    fn query_totp(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let accounts = [
            ("GitHub", "developer@github.com", "482 917", "482917", true),
            ("Cloudflare", "ops@draki.dev", "739 204", "739204", false),
            ("AWS Prod", "admin@prod-cluster", "195 640", "195640", false),
        ];
        accounts
            .into_iter()
            .enumerate()
            .filter(|(_, (issuer, acc, _, _, _))| {
                q.is_empty()
                    || issuer.to_ascii_lowercase().contains(&q)
                    || acc.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, (issuer, acc, display_code, raw_code, is_current))| PreviewItem {
                id: format!("otp:{idx}"),
                title: format!("{issuer} · {display_code}"),
                subtitle: format!("{acc} · Press Enter to copy 6-digit code"),
                badge: if is_current && self.context_app == "browser" {
                    "Current Site · 24s".to_string()
                } else {
                    "24s".to_string()
                },
                icon_key: "shield".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: raw_code.to_string(),
                copy_text: raw_code.to_string(),
                preview_title: format!("{issuer} (TOTP)"),
                preview_subtitle: "Encrypted Vault · Argon2id + AES-256-GCM".to_string(),
                preview_body: format!(
                    "Issuer:  {issuer}\nAccount: {acc}\nCode:    {display_code}\nTTL:     24s remaining\n\nDesktop Spark unlocks via macOS Touch ID / Keychain ACL and syncs encrypted totp_vault.enc.json over WebDAV."
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: if is_current && self.context_app == "browser" {
                    9_900
                } else {
                    9_000 - (idx as i64 * 20)
                },
            })
            .collect()
    }

    fn query_jwt(&self, body: &str) -> Vec<PreviewItem> {
        let token = if body.trim().is_empty() {
            DEMO_JWT
        } else {
            body.trim()
        };
        decode_jwt_items(token)
    }

    fn query_system_controls(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let all = vec![
            control_toggle(
                "dark_mode",
                "Dark Mode",
                "Toggle Light / Dark appearance live on this GPUI canvas",
                "moon",
                self.controls.dark_mode,
                &["dark", "light", "theme", "appearance"],
            ),
            control_toggle(
                "wifi",
                "Wi-Fi",
                "Toggle wireless radio without opening System Settings",
                "network",
                self.controls.wifi,
                &["wifi", "wi-fi", "network"],
            ),
            control_toggle(
                "muted",
                "Mute Audio",
                "Mute or unmute system output audio",
                "sliders",
                self.controls.muted,
                &["mute", "audio", "sound"],
            ),
            control_choices(
                "volume",
                "Output Volume",
                "Set system output volume inline",
                "sliders",
                &format!("{}%", self.controls.volume),
                ("0%", "50%", "100%"),
                &["volume", "sound", "audio"],
            ),
            control_toggle(
                "dock_autohide",
                "Dock Auto-Hide",
                "Automatically hide and show the macOS Dock",
                "monitor",
                self.controls.dock_autohide,
                &["dock", "hide", "autohide"],
            ),
            control_choices(
                "dock_position",
                "Dock Position",
                "Move macOS Dock edge inline",
                "monitor",
                &self.controls.dock_position,
                ("Left", "Bottom", "Right"),
                &["dock", "position", "left", "bottom", "right"],
            ),
            control_toggle(
                "hidden_files",
                "Finder Hidden Files",
                "Show or hide dotfiles in Finder",
                "folder",
                self.controls.show_hidden_files,
                &["hidden", "dotfiles", "finder"],
            ),
            control_toggle(
                "extensions",
                "File Extensions",
                "Always display filename extensions",
                "file-text",
                self.controls.show_extensions,
                &["extensions", "finder"],
            ),
            control_toggle(
                "desktop_icons",
                "Desktop Icons",
                "Hide desktop clutter during screen sharing",
                "monitor",
                self.controls.desktop_icons,
                &["desktop", "icons"],
            ),
            control_toggle(
                "keep_awake",
                "Keep Awake",
                "Prevent display sleep via caffeinate",
                "sparkle",
                self.controls.keep_awake,
                &["awake", "caffeinate", "sleep"],
            ),
        ];

        all.into_iter()
            .filter_map(|(mut item, keywords)| {
                if q.is_empty() {
                    item.score = 9_000;
                    Some(item)
                } else if item.title.to_ascii_lowercase().contains(&q)
                    || keywords.iter().any(|k| k.contains(&q) || q.contains(k))
                {
                    item.score = 6_200;
                    Some(item)
                } else {
                    None
                }
            })
            .collect()
    }

    fn query_docker(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let containers = [
            ("spark-postgres", "postgres:17-alpine", "5432/tcp"),
            ("spark-redis", "redis:7.4-alpine", "6379/tcp"),
            ("spark-webdav", "bytemark/webdav", "8080/tcp"),
        ];
        containers
            .into_iter()
            .enumerate()
            .filter(|(_, (name, image, _))| {
                q.is_empty()
                    || name.contains(&q)
                    || image.contains(&q)
            })
            .map(|(idx, (name, image, port))| {
                let stopped = self.stopped_containers.contains(name);
                let status = if stopped { "Exited" } else { "Up 3h" };
                PreviewItem {
                    id: format!("dk:{name}"),
                    title: name.to_string(),
                    subtitle: format!("{image} · {port} · Press Enter to {}", if stopped { "start" } else { "stop" }),
                    badge: status.to_string(),
                    icon_key: "docker".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "docker_toggle".to_string(),
                    payload: name.to_string(),
                    copy_text: format!("docker exec -it {name} sh"),
                    preview_title: name.to_string(),
                    preview_subtitle: format!("Container · {status}"),
                    preview_body: format!(
                        "Container: {name}\nImage:     {image}\nPorts:     {port}\nStatus:    {status}\n\nPress Enter to toggle Running / Stopped in this live preview."
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 9_400 - (idx as i64 * 15),
                }
            })
            .collect()
    }

    fn query_k8s(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        ["prod-us-east", "staging-eu-west", "kind-local"]
            .into_iter()
            .enumerate()
            .filter(|(_, ctx)| q.is_empty() || ctx.contains(&q))
            .map(|(idx, ctx)| {
                let active = self.active_k8s_ctx == ctx;
                PreviewItem {
                    id: format!("k8s:{ctx}"),
                    title: ctx.to_string(),
                    subtitle: if active {
                        "Active kubeconfig context".to_string()
                    } else {
                        "Press Enter to switch kubectl context".to_string()
                    },
                    badge: if active { "Current" } else { "Context" }.to_string(),
                    icon_key: "kubernetes".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "k8s_ctx".to_string(),
                    payload: ctx.to_string(),
                    copy_text: format!("kubectl config use-context {ctx}"),
                    preview_title: format!("Kubernetes · {ctx}"),
                    preview_subtitle: "Parsed locally from ~/.kube/config".to_string(),
                    preview_body: format!(
                        "Context:   {ctx}\nNamespace: default\nPods:      api-gateway-7d8f (Running)\n           worker-queue-4b1c (Running)\n\nPort Forward:\n  kubectl port-forward svc/api-gateway 8080:80"
                    ),
                    preview_path: String::new(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: if active { 9_800 } else { 9_100 - (idx as i64 * 15) },
                }
            })
            .collect()
    }

    fn query_ports(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let ports: &[(u16, &str, u32)] = &[
            (3000, "node (astro dev)", 41820),
            (5432, "postgres", 18442),
            (8080, "cargo-run (api)", 52109),
        ];
        ports
            .iter()
            .filter(|(p, proc_name, _)| {
                !self.freed_ports.contains(p)
                    && (q.is_empty()
                        || p.to_string().contains(&q)
                        || proc_name.to_ascii_lowercase().contains(&q))
            })
            .enumerate()
            .map(|(idx, (port, proc_name, pid))| PreviewItem {
                id: format!("port:{port}"),
                title: format!(":{port} · {proc_name}"),
                subtitle: format!("PID {pid} · TCP LISTEN · Press Enter to send SIGTERM"),
                badge: format!(":{port}"),
                icon_key: "network".to_string(),
                swatch_hex: String::new(),
                primary_action: "kill_port".to_string(),
                payload: port.to_string(),
                copy_text: format!("kill -TERM {pid}"),
                preview_title: format!("Port :{port}"),
                preview_subtitle: format!("{proc_name} (PID {pid})"),
                preview_body: format!(
                    "Address:  127.0.0.1:{port}\nProcess:  {proc_name}\nPID:      {pid}\nSafety:   Spark blocks PID <= 1 and its own PID.\n\nPress Enter to free :{port} in this live preview."
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_400 - (idx as i64 * 15),
            })
            .collect()
    }

    fn query_ssh(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let hosts = [
            ("prod-edge-01", "ubuntu@203.0.113.10", "Jump: bastion"),
            ("build-linux", "ci@198.51.100.24", "Direct · Ed25519"),
            ("home-nas", "admin@192.168.1.20", "LAN · Port 2222"),
        ];
        hosts
            .into_iter()
            .enumerate()
            .filter(|(_, (alias, addr, _))| {
                q.is_empty() || alias.contains(&q) || addr.contains(&q)
            })
            .map(|(idx, (alias, addr, meta))| PreviewItem {
                id: format!("ssh:{alias}"),
                title: alias.to_string(),
                subtitle: format!("{addr} · {meta}"),
                badge: "SSH".to_string(),
                icon_key: "terminal".to_string(),
                swatch_hex: String::new(),
                primary_action: "toast".to_string(),
                payload: format!("Opening terminal: ssh {alias}"),
                copy_text: format!("ssh {alias}"),
                preview_title: format!("ssh {alias}"),
                preview_subtitle: format!("~/.ssh/config · {meta}"),
                preview_body: format!(
                    "Host {alias}\n  HostName {addr}\n  IdentityFile ~/.ssh/id_ed25519\n\nCommand:\n  ssh {alias}"
                ),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_300 - (idx as i64 * 15),
            })
            .collect()
    }

    fn query_clipboard(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        self.clipboard_history
            .iter()
            .enumerate()
            .filter(|(_, (title, val, src))| {
                q.is_empty()
                    || title.to_ascii_lowercase().contains(&q)
                    || val.to_ascii_lowercase().contains(&q)
                    || src.to_ascii_lowercase().contains(&q)
            })
            .map(|(idx, (title, val, src))| PreviewItem {
                id: format!("cb:{idx}"),
                title: title.clone(),
                subtitle: src.clone(),
                badge: if src.contains("OCR") {
                    "OCR".to_string()
                } else {
                    "Clip".to_string()
                },
                icon_key: "clipboard".to_string(),
                swatch_hex: String::new(),
                primary_action: "copy".to_string(),
                payload: val.clone(),
                copy_text: val.clone(),
                preview_title: "Clipboard Entry".to_string(),
                preview_subtitle: src.clone(),
                preview_body: val.clone(),
                preview_path: String::new(),
                control_kind: String::new(),
                control_key: String::new(),
                control_on: false,
                control_value: String::new(),
                choice_a: String::new(),
                choice_b: String::new(),
                choice_c: String::new(),
                score: 9_400 - (idx as i64 * 15),
            })
            .collect()
    }

    fn query_crates(&self, body: &str) -> Vec<PreviewItem> {
        let q = body.trim().to_ascii_lowercase();
        let deps = [
            ("tokio", "1.42", "1.44.2"),
            ("serde_json", "1.0.135", "1.0.140"),
            ("reqwest", "0.13.0", "0.13.2"),
        ];
        deps.into_iter()
            .enumerate()
            .filter(|(_, (name, _, _))| q.is_empty() || name.contains(&q))
            .map(|(idx, (name, cur, latest))| {
                let updated = self.updated_deps.contains(name);
                PreviewItem {
                    id: format!("crate:{name}"),
                    title: format!("{name}  {cur} -> {latest}"),
                    subtitle: if updated {
                        "Updated in ~/projects/spark/Cargo.toml".to_string()
                    } else {
                        "Outdated in Cargo.toml · Press Enter for 1-click update".to_string()
                    },
                    badge: if updated { "Up to date" } else { "Update" }.to_string(),
                    icon_key: "package".to_string(),
                    swatch_hex: String::new(),
                    primary_action: "update_dep".to_string(),
                    payload: name.to_string(),
                    copy_text: format!("{name} = \"{latest}\""),
                    preview_title: format!("crates.io · {name}"),
                    preview_subtitle: "~/projects/spark/Cargo.toml".to_string(),
                    preview_body: format!(
                        "Manifest: ~/projects/spark/Cargo.toml\nCurrent:  {cur}\nLatest:   {latest}\nStatus:   {}\n\nPreserves comments, features, and ^ / ~ / = prefixes.",
                        if updated { "Updated" } else { "Update available" }
                    ),
                    preview_path: "~/projects/spark/Cargo.toml".to_string(),
                    control_kind: String::new(),
                    control_key: String::new(),
                    control_on: false,
                    control_value: String::new(),
                    choice_a: String::new(),
                    choice_b: String::new(),
                    choice_c: String::new(),
                    score: 9_400 - (idx as i64 * 15),
                }
            })
            .collect()
    }

    fn query_zip(&self, _body: &str) -> Vec<PreviewItem> {
        vec![PreviewItem {
            id: "zip:create".to_string(),
            title: "Compress Cargo.toml -> Cargo.toml.zip".to_string(),
            subtitle: "Active Finder selection · Supports -p password & ZIP-bomb guard".to_string(),
            badge: "ZIP".to_string(),
            icon_key: "archive".to_string(),
            swatch_hex: String::new(),
            primary_action: "zip_compress".to_string(),
            payload: "~/projects/spark/Cargo.toml".to_string(),
            copy_text: "~/projects/spark/Cargo.toml.zip".to_string(),
            preview_title: "ZIP Archive & Encrypt".to_string(),
            preview_subtitle: "Non-clobbering archive output".to_string(),
            preview_body: "Selected: ~/projects/spark/Cargo.toml (4.1 KB)\nOutput:   ~/projects/spark/Cargo.toml.zip\nSecurity: Central directory checked before extraction (rejects > 50k entries, > 2 GiB, ratio > 100:1, symlinks, Zip-Slip).".to_string(),
            preview_path: "~/projects/spark/Cargo.toml".to_string(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_300,
        }]
    }

    fn catalog_items(&self) -> Vec<CatalogEntry> {
        let mut items = vec![
            CatalogEntry {
                id: "app:vscode".to_string(),
                title: "Visual Studio Code".to_string(),
                han_alias: "代码编辑器".to_string(),
                subtitle: "Application · /Applications/Visual Studio Code.app".to_string(),
                badge: "App".to_string(),
                icon_key: "code".to_string(),
                preview_body: "Visual Studio Code\n\nRecent workspaces:\n  ~/projects/spark\n  ~/projects/draki".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:ghostty".to_string(),
                title: "Ghostty Terminal".to_string(),
                han_alias: "终端".to_string(),
                subtitle: "Application · GPU-accelerated terminal".to_string(),
                badge: "App".to_string(),
                icon_key: "terminal".to_string(),
                preview_body: "Ghostty Terminal\n\nContext Provider reads live working directory via proc_pidinfo / /proc/<pid>/cwd.".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:wechat".to_string(),
                title: "WeChat (wx / weixin)".to_string(),
                han_alias: "微信".to_string(),
                subtitle: "Application · Matched via embedded pinyin.bin".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "sparkle".to_string(),
                preview_body: "WeChat\n\nDemonstrates Spark's embedded 20,992-character toneless Mandarin pinyin index compiled straight into WebAssembly.".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:calculator".to_string(),
                title: "Calculator (jsq / jisuanqi)".to_string(),
                han_alias: "计算器".to_string(),
                subtitle: "Try typing `100 km to mi` or `2^16` directly".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "calculator".to_string(),
                preview_body: "Numbat Scientific Calculator\n\nEvaluate math, physics units, binary sizes, and trigonometry inline without opening an app.".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:settings".to_string(),
                title: "Spark Settings (sz / shezhi)".to_string(),
                han_alias: "设置".to_string(),
                subtitle: "Configure theme, Vim mode & toggle plugins ON/OFF".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "gear".to_string(),
                preview_body: "Spark Settings\n\nClick the Settings button in the toolbar to toggle individual plugins, switch Light/Dark themes, and inspect shortcuts.".to_string(),
                path: String::new(),
            },
        ];

        for entry in &self.entries {
            items.push(CatalogEntry {
                id: format!("cat-fs:{}", entry.path),
                title: entry.name.clone(),
                han_alias: entry.name.clone(),
                subtitle: format!("{} · {}", entry.path, entry.size_label),
                badge: if entry.is_dir {
                    "Folder".to_string()
                } else {
                    "File".to_string()
                },
                icon_key: entry.icon_key.clone(),
                preview_body: entry.preview_body.clone(),
                path: entry.path.clone(),
            });
        }
        items
    }
}

struct CatalogEntry {
    id: String,
    title: String,
    han_alias: String,
    subtitle: String,
    badge: String,
    icon_key: String,
    preview_body: String,
    path: String,
}

fn on_off(v: bool) -> &'static str {
    if v { "ON" } else { "OFF" }
}

fn strip_trigger<'a>(text: &'a str, trigger: &str) -> Option<&'a str> {
    let bytes = text.as_bytes();
    let tlen = trigger.len();
    if bytes.len() <= tlen {
        return None;
    }
    if !text[..tlen].eq_ignore_ascii_case(trigger) {
        return None;
    }
    let next = bytes[tlen];
    if next == b' ' || next == b'\t' {
        Some(text[tlen + 1..].trim_start())
    } else {
        None
    }
}

fn strip_prefix_ci<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    if text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&text[prefix.len()..])
    } else {
        None
    }
}

fn web_search_item(engine: &str, trigger: &str, query: &str) -> PreviewItem {
    let q = if query.trim().is_empty() {
        "draki gpui"
    } else {
        query.trim()
    };
    let url = if trigger == "gh" {
        format!("https://github.com/search?q={}", q.replace(' ', "+"))
    } else {
        format!("https://www.google.com/search?q={}", q.replace(' ', "+"))
    };
    PreviewItem {
        id: format!("web:{trigger}"),
        title: format!("Search {engine} for \"{q}\""),
        subtitle: url.clone(),
        badge: engine.to_string(),
        icon_key: if trigger == "gh" { "github" } else { "globe" }.to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: url.clone(),
        copy_text: url.clone(),
        preview_title: format!("{engine} Search"),
        preview_subtitle: format!("Trigger `{trigger} `"),
        preview_body: format!("Query: {q}\nURL:   {url}"),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 2_000,
    }
}

fn control_toggle(
    key: &str,
    title: &str,
    subtitle: &str,
    icon_key: &str,
    on: bool,
    keywords: &'static [&'static str],
) -> (PreviewItem, &'static [&'static str]) {
    let item = PreviewItem {
        id: format!("sys:{key}"),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: if on { "ON" } else { "OFF" }.to_string(),
        icon_key: icon_key.to_string(),
        swatch_hex: String::new(),
        primary_action: "control".to_string(),
        payload: key.to_string(),
        copy_text: format!("{title}: {}", on_off(on)),
        preview_title: title.to_string(),
        preview_subtitle: "Live Inline System Control".to_string(),
        preview_body: format!(
            "Control: {title}\nState:   {}\n\nClick the inline switch or press Enter / Space to toggle live without closing the launcher.",
            on_off(on)
        ),
        preview_path: String::new(),
        control_kind: "toggle".to_string(),
        control_key: key.to_string(),
        control_on: on,
        control_value: on_off(on).to_string(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 9_000,
    };
    (item, keywords)
}

fn control_choices(
    key: &str,
    title: &str,
    subtitle: &str,
    icon_key: &str,
    current: &str,
    choices: (&str, &str, &str),
    keywords: &'static [&'static str],
) -> (PreviewItem, &'static [&'static str]) {
    let item = PreviewItem {
        id: format!("sys:{key}"),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: current.to_string(),
        icon_key: icon_key.to_string(),
        swatch_hex: String::new(),
        primary_action: "control".to_string(),
        payload: key.to_string(),
        copy_text: format!("{title}: {current}"),
        preview_title: title.to_string(),
        preview_subtitle: "Live Inline Choice Control".to_string(),
        preview_body: format!(
            "Control: {title}\nCurrent: {current}\nOptions: {} · {} · {}\n\nClick any option chip inline or press Enter to cycle.",
            choices.0, choices.1, choices.2
        ),
        preview_path: String::new(),
        control_kind: "choices".to_string(),
        control_key: key.to_string(),
        control_on: false,
        control_value: current.to_string(),
        choice_a: choices.0.to_string(),
        choice_b: choices.1.to_string(),
        choice_c: choices.2.to_string(),
        score: 9_000,
    };
    (item, keywords)
}

// --- Real Numbat Calculator ---

fn numbat_base() -> &'static Mutex<numbat::Context> {
    static BASE: OnceLock<Mutex<numbat::Context>> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut ctx =
            numbat::Context::new(numbat::module_importer::BuiltinModuleImporter::default());
        let _ = ctx.interpret("use prelude", CodeSource::Internal);
        Mutex::new(ctx)
    })
}

pub fn evaluate_numbat(expr: &str) -> Option<PreviewItem> {
    let trimmed = expr.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .all(|c| c.is_ascii_alphabetic() || c == '_' || c == '-')
    {
        return None;
    }
    let mut ctx = {
        let guard = numbat_base().lock().ok()?;
        guard.clone()
    };
    let (stmts, result) = ctx.interpret(trimmed, CodeSource::Text).ok()?;
    if !matches!(result, InterpreterResult::Value(_)) {
        return None;
    }
    let markup = result.to_markup(
        stmts.last(),
        ctx.dimension_registry(),
        false,
        false,
        &FormatOptions::default(),
    );
    let formatted = markup
        .to_string()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_string();
    if formatted == trimmed {
        return None;
    }
    Some(PreviewItem {
        id: "calc:numbat".to_string(),
        title: formatted.clone(),
        subtitle: format!("= {trimmed} · Numbat Engine (WASM)"),
        badge: "Calculator".to_string(),
        icon_key: "calculator".to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: formatted.clone(),
        copy_text: formatted.clone(),
        preview_title: formatted.clone(),
        preview_subtitle: "Numbat Scientific & Unit Calculator".to_string(),
        preview_body: format!(
            "Expression:\n  {trimmed}\n\nResult:\n  {formatted}\n\nTry also:\n  2^16\n  100 km to miles\n  512 MiB in MB\n  sin(pi / 4)"
        ),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: 9_950,
    })
}

// --- Real Crown Hashes + Base64 ---

pub fn digest_all(data: &[u8]) -> (String, String, String, String, String, String) {
    let mut sha256 = Sha256::new();
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();
    let mut sha512 = Sha512::new();
    let mut blake2b = Blake2b256::new();
    let mut sm3 = Sm3::new();
    sha256.update(data);
    md5.update(data);
    sha1.update(data);
    sha512.update(data);
    blake2b.update(data);
    sm3.update(data);
    (
        hex_encode(&sha256.finalize()),
        hex_encode(&md5.finalize()),
        hex_encode(&sha1.finalize()),
        hex_encode(&sha512.finalize()),
        hex_encode(&blake2b.finalize()),
        hex_encode(&sm3.finalize()),
    )
}

fn format_digests(label: &str, data: &[u8]) -> String {
    let (sha256, md5, sha1, sha512, blake2b, sm3) = digest_all(data);
    format!(
        "Input: {label} ({} bytes)\n\nSHA-256:\n{sha256}\n\nMD5:\n{md5}\n\nSM3:\n{sm3}\n\nBLAKE2b-256:\n{blake2b}\n\nSHA-1:\n{sha1}\n\nSHA-512:\n{sha512}",
        data.len()
    )
}

fn hash_row(
    id: &str,
    title: &str,
    subtitle: &str,
    badge: &str,
    copy_text: &str,
    preview_body: &str,
    score: i64,
) -> PreviewItem {
    PreviewItem {
        id: id.to_string(),
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        badge: badge.to_string(),
        icon_key: "hash".to_string(),
        swatch_hex: String::new(),
        primary_action: "copy".to_string(),
        payload: copy_text.to_string(),
        copy_text: copy_text.to_string(),
        preview_title: format!("{badge} Digest"),
        preview_subtitle: "Computed live in WebAssembly via Crown".to_string(),
        preview_body: preview_body.to_string(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score,
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        })
        .collect();
    if cleaned.len() < 2 {
        return None;
    }
    let mut out = Vec::with_capacity((cleaned.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in cleaned {
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

// --- Real Color Parser & Converter ---

#[derive(Clone, Copy, Debug)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

fn parse_color(input: &str, allow_bare_hex: bool) -> Option<Rgb> {
    let s = input.trim().to_ascii_lowercase();
    if let Some(hex) = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")) {
        return parse_hex_rgb(hex);
    }
    if let Some(rgb) = named_color(&s) {
        return Some(rgb);
    }
    if let Some(inner) = s.strip_prefix("rgb(").and_then(|v| v.strip_suffix(')')) {
        let nums: Vec<u8> = inner
            .split([',', ' '])
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u8>().ok())
            .collect::<Option<Vec<_>>>()?;
        if nums.len() == 3 {
            return Some(Rgb {
                r: nums[0],
                g: nums[1],
                b: nums[2],
            });
        }
    }
    if allow_bare_hex {
        return parse_hex_rgb(&s);
    }
    None
}

fn parse_hex_rgb(hex: &str) -> Option<Rgb> {
    match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            Some(Rgb { r, g, b })
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(Rgb { r, g, b })
        }
        _ => None,
    }
}

fn named_color(name: &str) -> Option<Rgb> {
    let (r, g, b) = match name {
        "white" => (255, 255, 255),
        "black" => (0, 0, 0),
        "gray" | "grey" => (128, 128, 128),
        "red" => (239, 68, 68),
        "blue" => (43, 140, 255),
        "green" => (34, 197, 94),
        "emerald" => (16, 185, 129),
        "indigo" => (99, 102, 241),
        "purple" => (168, 85, 247),
        "coral" => (255, 127, 80),
        "amber" => (245, 158, 11),
        "cyan" => (6, 182, 212),
        "pink" => (236, 72, 153),
        _ => return None,
    };
    Some(Rgb { r, g, b })
}

fn color_items(c: &Rgb, base_score: i64) -> Vec<PreviewItem> {
    let hex = format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b);
    let rgb = format!("rgb({}, {}, {})", c.r, c.g, c.b);
    let (h, s, l) = rgb_to_hsl(*c);
    let hsl = format!("hsl({h:.0}, {s:.0}%, {l:.0}%)");
    let (ok_l, ok_c, ok_h) = rgb_to_oklch(*c);
    let oklch = format!("oklch({ok_l:.3} {ok_c:.3} {ok_h:.1})");
    let preview =
        format!("Swatch: {hex}\n\nHEX:   {hex}\nRGB:   {rgb}\nHSL:   {hsl}\nOKLCH: {oklch}");
    [
        ("HEX", hex.clone()),
        ("RGB", rgb),
        ("HSL", hsl),
        ("OKLCH", oklch),
    ]
    .into_iter()
    .enumerate()
    .map(|(idx, (fmt, val))| PreviewItem {
        id: format!("color:{fmt}"),
        title: val.clone(),
        subtitle: format!("{fmt} · Press Enter to copy"),
        badge: hex.clone(),
        icon_key: "palette".to_string(),
        swatch_hex: hex.clone(),
        primary_action: "copy".to_string(),
        payload: val.clone(),
        copy_text: val,
        preview_title: format!("Color {hex}"),
        preview_subtitle: "HEX · RGB · HSL · OKLCH".to_string(),
        preview_body: preview.clone(),
        preview_path: String::new(),
        control_kind: String::new(),
        control_key: String::new(),
        control_on: false,
        control_value: String::new(),
        choice_a: String::new(),
        choice_b: String::new(),
        choice_c: String::new(),
        score: base_score - (idx as i64 * 10),
    })
    .collect()
}

fn rgb_to_hsl(c: Rgb) -> (f64, f64, f64) {
    let r = f64::from(c.r) / 255.0;
    let g = f64::from(c.g) / 255.0;
    let b = f64::from(c.b) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f64::EPSILON {
        return (0.0, 0.0, l * 100.0);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < f64::EPSILON {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < f64::EPSILON {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, s * 100.0, l * 100.0)
}

fn rgb_to_oklch(c: Rgb) -> (f64, f64, f64) {
    fn to_linear(ch: u8) -> f64 {
        let v = f64::from(ch) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    let r = to_linear(c.r);
    let g = to_linear(c.g);
    let b = to_linear(c.b);
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let ok_l = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s;
    let ok_a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
    let ok_b = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
    let chroma = (ok_a * ok_a + ok_b * ok_b).sqrt();
    let mut hue = ok_b.atan2(ok_a).to_degrees();
    if hue < 0.0 {
        hue += 360.0;
    }
    (ok_l.clamp(0.0, 1.0), chroma, hue)
}

// --- JWT Decoder ---

fn looks_like_jwt(s: &str) -> bool {
    s.starts_with("eyJ") && s.split('.').count() == 3
}

fn decode_jwt_items(token: &str) -> Vec<PreviewItem> {
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 {
        return vec![PreviewItem {
            id: "jwt:invalid".to_string(),
            title: "Not a 3-part JWT token".to_string(),
            subtitle: "Paste an eyJ... token or leave blank to inspect demo JWT".to_string(),
            badge: "Invalid".to_string(),
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "preset".to_string(),
            payload: "jwt ".to_string(),
            copy_text: String::new(),
            preview_title: "JWT Inspector".to_string(),
            preview_subtitle: "100% offline — nothing sent over the network".to_string(),
            preview_body:
                "Paste a JWT (`header.payload.signature`) to decode header & claims offline."
                    .to_string(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 8_000,
        }];
    }
    let header_raw = base64_decode(parts[0])
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| "{}".to_string());
    let payload_raw = base64_decode(parts[1])
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| "{}".to_string());
    let header_val: serde_json::Value =
        serde_json::from_str(&header_raw).unwrap_or(serde_json::Value::Null);
    let payload_val: serde_json::Value =
        serde_json::from_str(&payload_raw).unwrap_or(serde_json::Value::Null);
    let header_pretty =
        serde_json::to_string_pretty(&header_val).unwrap_or_else(|_| header_raw.clone());
    let payload_pretty =
        serde_json::to_string_pretty(&payload_val).unwrap_or_else(|_| payload_raw.clone());
    let alg = header_val
        .get("alg")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let badge = if alg.eq_ignore_ascii_case("none") {
        "Unsigned".to_string()
    } else {
        format!("Valid · {alg}")
    };
    let sub = payload_val
        .get("sub")
        .and_then(|v| v.as_str())
        .unwrap_or("(no sub)");
    let preview = format!("HEADER ({alg}):\n{header_pretty}\n\nPAYLOAD:\n{payload_pretty}");
    vec![
        PreviewItem {
            id: "jwt:payload".to_string(),
            title: format!("JWT Payload · sub={sub}"),
            subtitle: "Decoded offline in WebAssembly · Press Enter to copy JSON".to_string(),
            badge,
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: payload_pretty.clone(),
            copy_text: payload_pretty,
            preview_title: "Decoded JWT Token".to_string(),
            preview_subtitle: format!("alg: {alg} · Offline decode"),
            preview_body: preview.clone(),
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_700,
        },
        PreviewItem {
            id: "jwt:header".to_string(),
            title: format!("JWT Header · {alg}"),
            subtitle: "Press Enter to copy header JSON".to_string(),
            badge: "Header".to_string(),
            icon_key: "certificate".to_string(),
            swatch_hex: String::new(),
            primary_action: "copy".to_string(),
            payload: header_pretty.clone(),
            copy_text: header_pretty,
            preview_title: "JWT Header".to_string(),
            preview_subtitle: format!("alg: {alg}"),
            preview_body: preview,
            preview_path: String::new(),
            control_kind: String::new(),
            control_key: String::new(),
            control_on: false,
            control_value: String::new(),
            choice_a: String::new(),
            choice_b: String::new(),
            choice_c: String::new(),
            score: 9_400,
        },
    ]
}

// --- Pure-Rust QR Matrix ---

pub fn render_qr_ascii(payload: &str) -> String {
    let Ok(code) = QrCode::new(payload.as_bytes()) else {
        return "Payload exceeds QR code capacity.".to_string();
    };
    let width = code.width();
    let colors = code.to_colors();
    let dark = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x >= width as isize || y >= width as isize {
            return false;
        }
        colors[(y as usize) * width + (x as usize)] == QrColor::Dark
    };
    let mut lines = Vec::new();
    let mut y = -1isize;
    while y <= width as isize {
        let mut line = String::with_capacity(width + 2);
        for x in -1..=width as isize {
            let top = dark(x, y);
            let bot = dark(x, y + 1);
            let ch = match (top, bot) {
                (true, true) => '#',
                (true, false) => '"',
                (false, true) => '.',
                (false, false) => ' ',
            };
            line.push(ch);
            line.push(ch);
        }
        lines.push(line);
        y += 2;
    }
    lines.join("\n")
}

// --- Clean URL & Case helpers ---

pub fn clean_url(url: &str) -> String {
    let Some((base, rest)) = url.split_once('?') else {
        return url.to_string();
    };
    let (query, frag) = match rest.split_once('#') {
        Some((q, f)) => (q, Some(f)),
        None => (rest, None),
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !key.is_empty()
                && !key.starts_with("utm_")
                && !matches!(
                    key.as_str(),
                    "fbclid" | "gclid" | "spm" | "vd_source" | "ref" | "igshid"
                )
        })
        .collect();
    let mut out = base.to_string();
    if !kept.is_empty() {
        out.push('?');
        out.push_str(&kept.join("&"));
    }
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in input.chars() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(ch.to_ascii_lowercase());
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    if words.is_empty() {
        words.push("spark".to_string());
    }
    words
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn to_camel(words: &[String]) -> String {
    let mut out = String::new();
    for (idx, w) in words.iter().enumerate() {
        if idx == 0 {
            out.push_str(w);
        } else {
            out.push_str(&capitalize(w));
        }
    }
    out
}

fn to_pascal(words: &[String]) -> String {
    words.iter().map(|w| capitalize(w)).collect()
}
