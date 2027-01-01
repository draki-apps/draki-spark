use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::catalog::CatalogEntry;
use super::color::{color_items, parse_color};
use super::controls::web_search_item;
use super::jwt::{decode_jwt_items, looks_like_jwt};
use super::numbat::evaluate_numbat;
use super::{PreviewEngine, PreviewItem};
use crate::pinyin;

impl PreviewEngine {
    pub(super) fn query_global(&self, query: &str) -> Vec<PreviewItem> {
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
}
