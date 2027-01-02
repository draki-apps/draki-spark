use super::controls::{control_choices, control_toggle};
use super::jwt::decode_jwt_items;
use super::qr::clean_url;
use super::{DEMO_JWT, PreviewEngine, PreviewItem};

impl PreviewEngine {
    pub(super) fn query_browser_tabs(&self, body: &str) -> Vec<PreviewItem> {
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
                "Spark v0.3.1 Release — GitHub Repository",
                "https://github.com/draki-apps/spark",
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

    pub(super) fn query_clipper(&self, body: &str) -> Vec<PreviewItem> {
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

    pub(super) fn query_totp(&self, body: &str) -> Vec<PreviewItem> {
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
                    "Issuer:  {issuer}\nAccount: {acc}\nCode:    {display_code}\nTTL:     24s remaining\n\nDesktop Spark unlocks via macOS Keychain (Touch ID), Windows Credential Manager (advapi32), or GNOME Keyring (secret-tool) and syncs encrypted totp_vault.enc.json over WebDAV."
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

    pub(super) fn query_jwt(&self, body: &str) -> Vec<PreviewItem> {
        let token = if body.trim().is_empty() {
            DEMO_JWT
        } else {
            body.trim()
        };
        decode_jwt_items(token)
    }

    pub(super) fn query_system_controls(&self, body: &str) -> Vec<PreviewItem> {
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
}
