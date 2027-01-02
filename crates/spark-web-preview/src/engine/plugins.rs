use super::controls::strip_trigger;
use super::{ActiveTriggerInfo, PluginToggle, PreviewEngine};

impl PreviewEngine {
    pub fn plugin_list(&self) -> Vec<PluginToggle> {
        let specs = [
            (
                "calc",
                "Numbat Calculator",
                "=",
                "Core",
                "Math, units & conversions (= 128 * 4, 100 km to mi)",
            ),
            (
                "notes",
                "Quick Notes & WebDAV",
                "note",
                "Core",
                "Markdown scratchpad, #tag filters & HTTPS Keychain sync",
            ),
            (
                "ai",
                "Quick AI (BYOK + Ollama)",
                "gpt",
                "AI",
                "Summarize, fix & @ollama local or Keychain BYOK chat",
            ),
            (
                "files",
                "File Browser & Preview",
                "~",
                "Core",
                "Browse paths, Tab ⇄ tool ring & ZIP inspection",
            ),
            (
                "rg",
                "Live Grep (ripgrep)",
                "rg",
                "Developer",
                "Context-pinned line search with split file preview",
            ),
            (
                "clipboard",
                "Clipboard & OCR History",
                "cb",
                "Core",
                "Password-manager excluded clips + screenshot OCR",
            ),
            (
                "color",
                "Color & WCAG Contrast",
                "color",
                "Developer",
                "HEX/RGB/HSL/OKLCH swatches & #fg vs #bg WCAG audit",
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
        if (trimmed_start.starts_with('/') || trimmed_start.starts_with('~'))
            && self.is_enabled("files")
        {
            return (
                Some(ActiveTriggerInfo {
                    key: "files".to_string(),
                    label: "Files".to_string(),
                    placeholder: "Browse folders & preview files...".to_string(),
                }),
                trimmed_start.to_string(),
            );
        }

        if let Some(rest) = trimmed_start.strip_prefix('=')
            && self.is_enabled("calc")
        {
            return (
                Some(ActiveTriggerInfo {
                    key: "calc".to_string(),
                    label: "Calculator".to_string(),
                    placeholder: "Evaluate = 128 * 4, 100 km to mi, 2^16...".to_string(),
                }),
                rest.trim_start().to_string(),
            );
        }

        let triggers: &[(&str, &str, &str, &str)] = &[
            (
                "notes",
                "notes",
                "Quick Notes",
                "Filter #work, #release or type text to capture...",
            ),
            (
                "note",
                "notes",
                "Quick Notes",
                "Filter #work, #release or type text to capture...",
            ),
            (
                "memo",
                "notes",
                "Quick Notes",
                "Filter #work, #release or type text to capture...",
            ),
            (
                "gpt",
                "ai",
                "Quick AI",
                "Try summarize, fix, or @ollama <prompt>...",
            ),
            (
                "ai",
                "ai",
                "Quick AI",
                "Try summarize, fix, or @ollama <prompt>...",
            ),
            (
                "rg",
                "rg",
                "Live Grep",
                "Search lines across ~/projects/spark...",
            ),
            ("hash", "hash", "Hash & B64", "Text or Base64 to digest..."),
            (
                "color",
                "color",
                "Color",
                "Enter #hex, #1e293b vs #ffffff, rgb(...)",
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
            (
                "sys",
                "system",
                "System",
                "Toggle macOS / Windows / GNOME controls...",
            ),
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
}
