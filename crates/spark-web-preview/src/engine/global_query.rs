use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use super::catalog::CatalogEntry;
use super::color::{color_items, parse_color};
use super::contrast::{contrast_items, parse_contrast_pair};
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
        let lower = trimmed.to_ascii_lowercase();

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

        // 3. Direct WCAG 2.1 contrast pair (`#1e293b vs #ffffff`) or single color
        if self.is_enabled("color") {
            if let Some((fg, bg)) = parse_contrast_pair(trimmed, false) {
                results.extend(contrast_items(fg, bg, 9_600));
            } else if let Some(parsed) = parse_color(trimmed, false) {
                results.extend(color_items(&parsed, 9_100));
            }
        }

        // 4. Direct bare-keyword previews for `note`/`notes`/`memo` and `gpt`/`ai`
        if self.is_enabled("notes") && matches!(lower.as_str(), "note" | "notes" | "memo") {
            results.extend(self.query_notes(""));
        }
        if self.is_enabled("ai") && matches!(lower.as_str(), "gpt" | "ai") {
            results.extend(self.query_ai(""));
        }

        // 5. Direct hash / base64 shorthand (sha256 ..., md5 ..., sm3 ..., b64 ...)
        if self.is_enabled("hash")
            && (lower.starts_with("sha256 ")
                || lower.starts_with("md5 ")
                || lower.starts_with("sm3 ")
                || lower.starts_with("b64 "))
        {
            results.extend(self.query_hash(trimmed));
        }

        // 6. Direct plugin keyword entry (Press Enter to enter plugin)
        let plugin_entries = [
            (
                "note",
                "notes",
                "Quick Notes & WebDAV Scratchpad",
                "note",
                "Filter #work / #release or capture Markdown memos",
            ),
            (
                "gpt",
                "ai",
                "Quick AI (BYOK + Local Ollama)",
                "sparkle",
                "Try `gpt summarize`, `gpt fix`, or `gpt @ollama`",
            ),
            (
                "rg",
                "rg",
                "Live Grep (ripgrep)",
                "file-code",
                "Context-pinned code search across ~/projects/spark",
            ),
            (
                "color",
                "color",
                "Color & WCAG Contrast",
                "palette",
                "Enter #hex, #1e293b vs #ffffff, rgb(...)",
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
                    score: if exact { 9_950 } else { 5_400 },
                });
            }
        }

        // 7. Inline OS controls matching keywords
        if self.is_enabled("system") {
            for item in self.query_system_controls(trimmed) {
                if item.score >= 4_500 {
                    results.push(item);
                }
            }
        }

        // 8. Fuzzy + Pinyin catalog + SQLite-style frecency boost
        let mut matcher = Matcher::new(Config::DEFAULT);
        let pattern = Pattern::parse(trimmed, CaseMatching::Ignore, Normalization::Smart);
        let mut buf = Vec::new();

        for entry in self.catalog_items() {
            let CatalogEntry {
                id,
                title,
                han_alias,
                subtitle,
                mut badge,
                icon_key,
                preview_body,
                path,
                preset_query,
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
                let launches = self.launch_counts.get(&id).copied().unwrap_or(0);
                if launches >= 2 {
                    badge = format!("Latched {launches}x");
                } else if launches == 1 {
                    badge = format!("{badge} · 1x");
                }
                let (action, payload) = if !preset_query.is_empty() {
                    ("complete".to_string(), preset_query)
                } else if path.is_empty() {
                    ("launch_app".to_string(), format!("{id}|{title}"))
                } else {
                    ("open_path".to_string(), path.clone())
                };
                results.push(PreviewItem {
                    id,
                    title: title.clone(),
                    subtitle,
                    badge,
                    icon_key,
                    swatch_hex: String::new(),
                    primary_action: action,
                    payload,
                    copy_text: if path.is_empty() {
                        title.clone()
                    } else {
                        path.clone()
                    },
                    preview_title: title,
                    preview_subtitle: if path.is_empty() {
                        "0ms Local Search · SQLite Frecency".to_string()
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
                    score: score + 1_200 + i64::from(launches) * 850,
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
