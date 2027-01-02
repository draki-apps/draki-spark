use super::hashing::{digest_all, format_digests};
use super::qr::clean_url;
use super::{PreviewEngine, PreviewItem};

impl PreviewEngine {
    pub(super) fn empty_state_items(&self) -> Vec<PreviewItem> {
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
                        preview_body: "Account: developer@github.com\nIssuer:  GitHub\nCode:    482 917\nWindow:  24s remaining (SHA-1 · 30s)\nVault:   Argon2id + AES-256-GCM (Keychain / Credential Mgr / GNOME Keyring)".to_string(),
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
                        copy_text: digest_all(b"draki-spark v0.3.1").0,
                        preview_title: "Cargo.toml Checksums".to_string(),
                        preview_subtitle: "Crown Single-Pass Stream · 6.5 KB".to_string(),
                        preview_body: format_digests("Cargo.toml", b"draki-spark v0.3.1"),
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
}
