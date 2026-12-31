use std::collections::HashMap;

use draki_contract::{draki_actions, draki_model};

/// Flat result row rendered by the GPUI launcher.
#[derive(Debug, Clone, Default)]
pub struct DisplayItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: String,
    pub icon_key: String,
    pub icon_path: String,
    /// Phosphor file-icon category. Empty unless `icon_key` is `file` or `folder`.
    pub icon_category: String,
    pub badge: String,
    /// Exact `#RRGGBB` (or short hex) when this row is a color swatch. Empty otherwise.
    pub swatch: String,
    pub path: String,
    pub preview_text: String,
    pub autocomplete: String,
    pub primary_action: String,
    pub can_reveal: bool,
    pub can_copy_path: bool,
    pub secondary_actions: Vec<SecondaryActionDisplay>,
    pub control_kind: String,
    pub control_checked: bool,
    pub control_value: String,
    pub control_options: Vec<ControlChoiceDisplay>,
}

/// One plugin-declared footer slot (`Alt+1`…`Alt+5`, Vim `A S D F G`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecondaryActionDisplay {
    pub id: String,
    pub label: String,
    pub shortcut_hint: String,
    pub icon_key: String,
    pub icon_path: String,
    pub tooltip: String,
    pub letter: String,
}

/// One segment of an inline choices control.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ControlChoiceDisplay {
    pub value: String,
    pub label: String,
}

/// One clickable segment of the path bar (`~` › project › file).
#[derive(Debug, Clone, Default)]
pub struct PathBreadcrumbDisplay {
    pub label: String,
    /// Directory segments end with `/`. Empty when the segment is a collapsed ellipsis.
    pub path: String,
}

/// Child entry rendered inside the directory preview pane.
#[derive(Debug, Clone, Default)]
pub struct PreviewDirEntryDisplay {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub meta: String,
    pub icon_category: String,
}

/// Toggleable core, built-in, or WASM plugin shown in settings.
#[derive(Debug, Clone, Default)]
pub struct PluginDisplay {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub description: String,
    pub domains: String,
    pub category: String,
    pub enabled: bool,
}

/// Dedicated plugin global hotkey (such as `Alt+Cmd+V` / `Ctrl+Shift+V` for Clipboard History).
#[derive(Debug, Clone, Default)]
pub struct PluginHotkeyDisplay {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

/// Browser whose bookmarks and history may be scanned.
#[derive(Debug, Clone, Default)]
pub struct BrowserSourceDisplay {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

/// One Normal-mode footer slot. Letters stay aligned with `activate_leap_action`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeapActionDisplay {
    pub letter: String,
    pub label: String,
    pub hint: String,
    pub test_id: String,
    pub action: String,
}

/// A jump-list location: the query plus the selected result id.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JumpEntry {
    pub query: String,
    pub selected_id: String,
}

/// Saved snippet shown in Settings, including the editor refill text and a one-line preview.
#[derive(Debug, Clone, Default)]
pub struct SnippetDisplay {
    pub id: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub keywords_text: String,
    pub body: String,
    pub body_preview: String,
}

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub query: String,
    /// Text shown in the search field. Keyword triggers hide their alias here.
    pub query_input: String,
    /// Backspace just restored a keyword alias, so the trailing space must not re-collapse.
    pub keyword_expanded: bool,
    pub trigger_kind: String,
    pub trigger_label: String,
    pub trigger_keyword: String,
    pub trigger_placeholder: String,
    pub items: Vec<DisplayItem>,
    pub selected_index: usize,
    pub selected_path: String,
    pub selected_preview: String,
    pub selected_kind: String,
    pub selected_primary_action: String,
    pub selected_primary_label: String,
    pub selected_can_reveal: bool,
    pub selected_can_preview: bool,
    pub selected_can_copy_path: bool,
    pub selected_actions: Vec<SecondaryActionDisplay>,
    pub selected_control_kind: String,
    pub selected_autocomplete: String,
    pub can_preview_right: bool,
    pub can_drill_right: bool,
    pub can_step_left: bool,
    pub preview_open: bool,
    pub preview_loading: bool,
    pub preview_path: String,
    pub preview_name: String,
    pub preview_kind: String,
    pub preview_icon_category: String,
    pub preview_language: String,
    pub preview_summary: String,
    pub preview_markdown: String,
    pub preview_truncated: bool,
    pub preview_entries: Vec<PreviewDirEntryDisplay>,
    pub preview_image_path: String,
    pub preview_width: u32,
    pub preview_height: u32,
    pub preview_page: u32,
    pub preview_page_count: u32,
    pub preview_duration_ms: u64,
    pub preview_duration_label: String,
    pub can_quick_look: bool,
    pub path_breadcrumbs: Vec<PathBreadcrumbDisplay>,
    pub searching: bool,
    pub status_toast: String,
    pub show_settings: bool,
    pub show_onboarding: bool,
    pub active_hotkey: String,
    pub spotlight_conflict: bool,
    pub spotlight_disabled_by_spark: bool,
    pub hotkey_guidance: String,
    pub github_token_saved: bool,
    pub plugins: Vec<PluginDisplay>,
    pub plugin_hotkeys: Vec<PluginHotkeyDisplay>,
    pub browser_sources: Vec<BrowserSourceDisplay>,
    pub snippets: Vec<SnippetDisplay>,
    pub snippet_id: String,
    pub snippet_name: String,
    pub snippet_keywords: String,
    pub snippet_body: String,
    pub buffer_count: usize,
    /// Vim / Leap mode. Persisted in `<config_dir>/preferences.json`; defaults on.
    pub vim_mode: bool,
    /// `true` in Normal / Leap mode. Every fresh summon starts in Insert (`false`).
    pub vim_normal: bool,
    pub show_cheatsheet: bool,
    /// First result row currently in the viewport. Leap badges `1`–`9` are relative to this.
    pub visible_first_index: usize,
    pub leap_actions: Vec<LeapActionDisplay>,
    pub jump_list: Vec<JumpEntry>,
    /// Index of the current jump-list entry. Forward entries live after the cursor.
    pub jump_cursor: usize,
    pub pending_jump_id: String,
    pub jump_nav: bool,
    pub summon_jump_armed: bool,
    pub show_snippet_fill: bool,
    pub snippet_fill_name: String,
    pub snippet_fill_body: String,
    pub snippet_fill_clipboard: String,
    pub snippet_fill_preview: String,
    pub snippet_fill_count: usize,
    pub snip_index_0: u32,
    pub snip_label_0: String,
    pub snip_value_0: String,
    pub snip_index_1: u32,
    pub snip_label_1: String,
    pub snip_value_1: String,
    pub snip_index_2: u32,
    pub snip_label_2: String,
    pub snip_value_2: String,
    pub snip_index_3: u32,
    pub snip_label_3: String,
    pub snip_value_3: String,
    pub snip_index_4: u32,
    pub snip_label_4: String,
    pub snip_value_4: String,
    pub snip_index_5: u32,
    pub snip_label_5: String,
    pub snip_value_5: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            query: String::new(),
            query_input: String::new(),
            keyword_expanded: false,
            trigger_kind: "none".to_string(),
            trigger_label: String::new(),
            trigger_keyword: String::new(),
            trigger_placeholder: ROOT_PLACEHOLDER.to_string(),
            items: Vec::new(),
            selected_index: 0,
            selected_path: String::new(),
            selected_preview: String::new(),
            selected_kind: String::new(),
            selected_primary_action: String::new(),
            selected_primary_label: String::new(),
            selected_can_reveal: false,
            selected_can_preview: false,
            selected_can_copy_path: false,
            selected_actions: Vec::new(),
            selected_control_kind: String::new(),
            selected_autocomplete: String::new(),
            can_preview_right: false,
            can_drill_right: false,
            can_step_left: false,
            preview_open: false,
            preview_loading: false,
            preview_path: String::new(),
            preview_name: String::new(),
            preview_kind: String::new(),
            preview_icon_category: String::new(),
            preview_language: String::new(),
            preview_summary: String::new(),
            preview_markdown: String::new(),
            preview_truncated: false,
            preview_entries: Vec::new(),
            preview_image_path: String::new(),
            preview_width: 0,
            preview_height: 0,
            preview_page: 0,
            preview_page_count: 0,
            preview_duration_ms: 0,
            preview_duration_label: String::new(),
            can_quick_look: false,
            path_breadcrumbs: Vec::new(),
            searching: true,
            status_toast: String::new(),
            show_settings: false,
            show_onboarding: false,
            active_hotkey: "Alt+Space".to_string(),
            spotlight_conflict: false,
            spotlight_disabled_by_spark: false,
            hotkey_guidance: String::new(),
            github_token_saved: false,
            plugins: Vec::new(),
            plugin_hotkeys: Vec::new(),
            browser_sources: Vec::new(),
            snippets: Vec::new(),
            snippet_id: String::new(),
            snippet_name: String::new(),
            snippet_keywords: String::new(),
            snippet_body: String::new(),
            buffer_count: 0,
            vim_mode: true,
            vim_normal: false,
            show_cheatsheet: false,
            visible_first_index: 0,
            leap_actions: Vec::new(),
            jump_list: Vec::new(),
            jump_cursor: 0,
            pending_jump_id: String::new(),
            jump_nav: false,
            summon_jump_armed: false,
            show_snippet_fill: false,
            snippet_fill_name: String::new(),
            snippet_fill_body: String::new(),
            snippet_fill_clipboard: String::new(),
            snippet_fill_preview: String::new(),
            snippet_fill_count: 0,
            snip_index_0: 0,
            snip_label_0: String::new(),
            snip_value_0: String::new(),
            snip_index_1: 0,
            snip_label_1: String::new(),
            snip_value_1: String::new(),
            snip_index_2: 0,
            snip_label_2: String::new(),
            snip_value_2: String::new(),
            snip_index_3: 0,
            snip_label_3: String::new(),
            snip_value_3: String::new(),
            snip_index_4: 0,
            snip_label_4: String::new(),
            snip_value_4: String::new(),
            snip_index_5: 0,
            snip_label_5: String::new(),
            snip_value_5: String::new(),
        }
    }
}

const ROOT_PLACEHOLDER: &str = "Search apps, files, math, or gg · ddg · gpt · gh · cb · /";
const LEAP_LETTERS: [&str; 5] = ["A", "S", "D", "F", "G"];
const JUMP_LIMIT: usize = 32;
const FULL_PAGE_ROWS: usize = 8;
const HALF_PAGE_ROWS: usize = 4;

struct QueryChrome {
    input: String,
    kind: String,
    label: String,
    keyword: String,
    placeholder: String,
}

fn strip_keyword(query: &str, keyword: &str) -> String {
    let trimmed = query.trim();
    if keyword.is_empty() {
        return String::new();
    }
    let (head, rest) = trimmed
        .split_once(char::is_whitespace)
        .unwrap_or((trimmed, ""));
    if head.eq_ignore_ascii_case(keyword) {
        rest.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn parent_browse_query(query: &str) -> Option<String> {
    let trimmed = query.trim();
    if !trimmed.starts_with('/') && !trimmed.starts_with('~') {
        return None;
    }
    let without_trailing = trimmed.trim_end_matches('/');
    if without_trailing.is_empty() || without_trailing == "~" {
        return None;
    }
    let slash = without_trailing.rfind('/')?;
    if slash == 0 {
        return Some("/".to_string());
    }
    Some(format!("{}/", &without_trailing[..slash]))
}

fn is_png_path(path: &str) -> bool {
    std::path::Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

fn clipboard_image_on_disk(kind: &str, path: &str) -> bool {
    kind == "clipboard" && is_png_path(path) && std::path::Path::new(path.trim()).is_file()
}

fn format_preview_duration(duration_ms: u64) -> String {
    if duration_ms == 0 {
        return String::new();
    }
    let total_seconds = duration_ms / 1000;
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}
fn preview_trigger(query: &str) -> (&str, &str, &str, &str) {
    let trimmed = query.trim_start();
    if trimmed.starts_with('/') || trimmed.starts_with('~') {
        return ("files", "Files", "", "Search files and folders");
    }
    let keyword = trimmed.split_whitespace().next().unwrap_or("");
    let folded = keyword.to_ascii_lowercase();
    match folded.as_str() {
        "gg" => ("google", "Google", keyword, "Search Google"),
        "ddg" => ("duckduckgo", "DuckDuckGo", keyword, "Search DuckDuckGo"),
        "gh" => ("github", "GitHub", keyword, "Search GitHub"),
        "wiki" => ("wiki", "Wiki", keyword, "Search Wikipedia"),
        "yt" | "youtube" => ("youtube", "YouTube", keyword, "Search YouTube"),
        "cb" => (
            "clipboard",
            "Clipboard",
            keyword,
            "Search clipboard history",
        ),
        "gpt" | "ai" | "claude" | "grok" | "gemini" | "pplx" => (
            "ai",
            "AI Chat",
            keyword,
            "Ask AI or type @model <prompt> (e.g. @o3, @grok, @claude)",
        ),
        "em" => ("emoji", "Emoji", keyword, "Search emoji (English / 中文)"),
        "dev" => (
            "devtools",
            "DevTools",
            keyword,
            "uuid, b64, url, sha256, color, ts, json",
        ),
        "tr" => (
            "translate",
            "Translate",
            keyword,
            "Translate text or en:ja <text>",
        ),
        "bm" => (
            "bookmarks",
            "Bookmarks",
            keyword,
            "Search browser bookmarks",
        ),
        "bh" => ("history", "History", keyword, "Search browser history"),
        "bw" => ("bitwarden", "Bitwarden", keyword, "Search Bitwarden vault"),
        "ts" => ("tailscale", "Tailscale", keyword, "Search Tailscale nodes"),
        "kill" => ("kill", "Processes", keyword, "Search running processes"),
        "snip" => ("snippets", "Snippets", keyword, "Search text snippets"),
        "code" => (
            "code",
            "Projects",
            keyword,
            "Search VS Code, Cursor & Zed projects",
        ),
        "sys" => (
            "system",
            "System",
            keyword,
            "Dark/Light mode, wallpaper, OS settings",
        ),
        "ql" => (
            "quicklink",
            "Quicklink",
            keyword,
            "Search quicklinks or type <keyword> <query>",
        ),
        "win" => (
            "windows",
            "Windows",
            keyword,
            "Switch to any open window...",
        ),
        "menu" => (
            "menu",
            "Menu Bar",
            keyword,
            "Search frontmost app menu commands...",
        ),
        "wm" => (
            "window",
            "Window",
            keyword,
            "Left half, right half, center, maximize, next display...",
        ),
        "buf" => ("buffer", "Buffer", keyword, "Filter buffered files"),
        "case" => (
            "case",
            "Case",
            keyword,
            "Type text to convert case (e.g. helloWorld)",
        ),
        "color" => (
            "color",
            "Color",
            keyword,
            "Enter #hex, rgb(...), hsl(...), or oklch(...)",
        ),
        "rg" => (
            "rg",
            "Grep",
            keyword,
            "Search file contents (supports -t rs, -i, ...)",
        ),
        "hash" | "b64" => (
            "hash",
            "Hash",
            keyword,
            "Text, file path, checksum, or Base64",
        ),
        "zip" => (
            "archive",
            "Archive",
            keyword,
            "Compress the selection, or extract a .zip",
        ),
        "top" => (
            "top",
            "Processes",
            keyword,
            "Filter processes, or type cpu / mem",
        ),
        "port" => (
            "port",
            "Ports",
            keyword,
            "Filter by port number (e.g. 3000) or process name",
        ),
        "tab" => (
            "tabs",
            "Tabs",
            keyword,
            "Search open browser tabs by title or URL",
        ),
        "qr" => (
            "qr",
            "QR Code",
            keyword,
            "Enter URL or text (empty uses active browser tab URL)",
        ),
        "dk" => (
            "docker",
            "Docker",
            keyword,
            "Containers, or `img <name>` to search & run images",
        ),
        "k8s" => (
            "k8s",
            "Kubernetes",
            keyword,
            "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward",
        ),
        "ssh" => (
            "ssh",
            "SSH",
            keyword,
            "Search SSH hosts by alias, IP, or user",
        ),
        "crate" => (
            "crates",
            "Crates",
            keyword,
            "Search crates.io (or empty to check Cargo.toml updates)",
        ),
        "npm" => (
            "npm",
            "npm",
            keyword,
            "Search npm packages (or empty to check package.json updates)",
        ),
        "clip" => (
            "clip",
            "Clipper",
            keyword,
            "Clean URL or clip active tab as Markdown",
        ),
        "otp" => (
            "otp",
            "2FA / Secrets",
            keyword,
            "Search 2FA codes, otp add <uri>, pw 24, or key ed25519",
        ),
        "jwt" => (
            "jwt",
            "JWT / Cert",
            keyword,
            "Paste a JWT (eyJ...) or select a .pem/.crt/.cer file",
        ),
        "img" => (
            "image",
            "Image & Scan",
            keyword,
            "Scan document, convert PNG/JPG/WebP, strip EXIF, or merge to PDF",
        ),
        "pdf" => (
            "pdf",
            "PDF",
            keyword,
            "Merge selected PDFs, extract text/OCR, or export pages as PNG",
        ),
        "ocr" => (
            "ocr",
            "OCR & QR",
            keyword,
            "Capture screen OCR, scan QR code from screen/clipboard/image",
        ),
        "f" if trimmed.split_whitespace().nth(1).is_some() => {
            ("files", "Files", keyword, "Search files")
        }
        _ => ("none", "", "", ROOT_PLACEHOLDER),
    }
}

/// Argument after a committed `keyword ` alias. `None` until the separator is typed.
fn collapsed_argument(raw: &str, kind: &str, keyword: &str) -> Option<String> {
    if kind == "none" || keyword.is_empty() || keyword == "/" || keyword == "~" {
        return None;
    }
    let (head, rest) = raw.trim_start().split_once(char::is_whitespace)?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    Some(rest.trim_start().to_string())
}

fn join_keyword(keyword: &str, visible: &str) -> String {
    if visible.is_empty() {
        format!("{keyword} ")
    } else {
        format!("{keyword} {visible}")
    }
}

fn is_path_trigger(kind: &str, keyword: &str) -> bool {
    kind == "files" && (keyword.is_empty() || keyword == "/" || keyword == "~")
}

fn query_chrome(
    raw: &str,
    kind: &str,
    label: &str,
    keyword: &str,
    placeholder: &str,
    expanded: bool,
) -> QueryChrome {
    if expanded {
        return QueryChrome {
            input: raw.to_string(),
            kind: "none".to_string(),
            label: String::new(),
            keyword: String::new(),
            placeholder: ROOT_PLACEHOLDER.to_string(),
        };
    }
    if let Some(argument) = collapsed_argument(raw, kind, keyword) {
        return QueryChrome {
            input: argument,
            kind: kind.to_string(),
            label: label.to_string(),
            keyword: keyword.to_string(),
            placeholder: placeholder.to_string(),
        };
    }
    if is_path_trigger(kind, keyword) {
        return QueryChrome {
            input: raw.to_string(),
            kind: kind.to_string(),
            label: label.to_string(),
            keyword: keyword.to_string(),
            placeholder: placeholder.to_string(),
        };
    }
    QueryChrome {
        input: raw.to_string(),
        kind: "none".to_string(),
        label: String::new(),
        keyword: String::new(),
        placeholder: ROOT_PLACEHOLDER.to_string(),
    }
}

fn color_swatch(icon_key: &str, badge: &str) -> String {
    if icon_key != "palette" {
        return String::new();
    }
    let trimmed = badge.trim();
    if is_hex_color(trimmed) {
        trimmed.to_string()
    } else {
        String::new()
    }
}

fn is_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

const MAX_BREADCRUMBS: usize = 4;

/// Splits a browse path into clickable crumbs. More than four segments collapse to
/// `root › … › parent › current` so the 780px path bar stays on one line.
fn build_path_breadcrumbs(raw: &str, last_is_file: bool) -> Vec<PathBreadcrumbDisplay> {
    let shortened = spark_core::files::shorten_home_path(raw.trim());
    let shortened = shortened.trim();
    if shortened.is_empty() {
        return Vec::new();
    }
    if shortened == "~" || shortened == "~/" {
        return vec![PathBreadcrumbDisplay {
            label: "~".to_string(),
            path: "~/".to_string(),
        }];
    }
    if shortened == "/" {
        return vec![PathBreadcrumbDisplay {
            label: "/".to_string(),
            path: "/".to_string(),
        }];
    }

    let (root_label, root_path, rest) = if let Some(rest) = shortened.strip_prefix("~/") {
        ("~", "~/", rest)
    } else if let Some(rest) = shortened.strip_prefix('/') {
        ("/", "/", rest)
    } else {
        ("", "", shortened)
    };
    let last_is_file = last_is_file && !shortened.ends_with('/');
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    if parts.is_empty() && root_label.is_empty() {
        return Vec::new();
    }
    if parts.is_empty() {
        return vec![PathBreadcrumbDisplay {
            label: root_label.to_string(),
            path: root_path.to_string(),
        }];
    }

    let mut crumbs = Vec::new();
    if !root_label.is_empty() {
        crumbs.push(PathBreadcrumbDisplay {
            label: root_label.to_string(),
            path: root_path.to_string(),
        });
    }
    let mut acc = if root_path == "~/" {
        "~".to_string()
    } else {
        String::new()
    };
    let last_index = parts.len() - 1;
    for (index, part) in parts.iter().enumerate() {
        acc = if root_path == "/" && acc.is_empty() {
            format!("/{part}")
        } else if acc.is_empty() {
            (*part).to_string()
        } else {
            format!("{acc}/{part}")
        };
        let is_file = last_is_file && index == last_index;
        let path = if is_file {
            acc.clone()
        } else {
            format!("{acc}/")
        };
        crumbs.push(PathBreadcrumbDisplay {
            label: (*part).to_string(),
            path,
        });
    }
    collapse_breadcrumbs(crumbs)
}

fn collapse_breadcrumbs(crumbs: Vec<PathBreadcrumbDisplay>) -> Vec<PathBreadcrumbDisplay> {
    if crumbs.len() <= MAX_BREADCRUMBS {
        return crumbs;
    }
    vec![
        crumbs[0].clone(),
        PathBreadcrumbDisplay {
            label: "…".to_string(),
            path: String::new(),
        },
        crumbs[crumbs.len() - 2].clone(),
        crumbs[crumbs.len() - 1].clone(),
    ]
}

fn displayed_path_is_file(path: &str, kind: &str, name: &str) -> bool {
    let path = path.trim();
    if path.is_empty() || path.ends_with('/') || path == "~" || path == "/" {
        return false;
    }
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if matches!(kind, "directory" | "folder") {
        return !name.is_empty() && base != name;
    }
    true
}

fn icon_category_for_item(icon_key: &str, kind: &str, path: &str, title: &str) -> String {
    let is_dir = matches!(icon_key, "folder") || matches!(kind, "folder" | "directory");
    let is_file = icon_key == "file" || kind == "file";
    if !is_dir && !is_file {
        return String::new();
    }
    let name = if path.is_empty() { title } else { path };
    file_icon_category(name, is_dir).to_string()
}

/// Matches fastnet `resolveFileIconCategory`: directories are folders, and a
/// leading or trailing dot means a generic file (so `.env` stays `file`).
fn file_icon_category(name: &str, is_directory: bool) -> &'static str {
    if is_directory {
        return "folder";
    }
    let base = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    let Some((stem, ext)) = base.rsplit_once('.') else {
        return "file";
    };
    if stem.is_empty() || ext.is_empty() {
        return "file";
    }
    match ext {
        "pdf" => "pdf",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "heif" | "avif" | "bmp"
        | "ico" | "tiff" | "tif" => "image",
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "wmv" | "flv" => "video",
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "opus" | "wma" => "audio",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "7z" | "rar" => "archive",
        "doc" | "docx" | "odt" | "rtf" | "pages" => "document",
        "xls" | "xlsx" | "csv" | "ods" | "numbers" => "spreadsheet",
        "ppt" | "pptx" | "key" | "odp" => "presentation",
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "rs" | "py" | "go" | "c" | "cc" | "cpp"
        | "h" | "hpp" | "java" | "kt" | "kts" | "swift" | "rb" | "php" | "cs" | "sh" | "bash"
        | "zsh" | "json" | "yaml" | "yml" | "toml" | "xml" | "html" | "htm" | "css" | "scss"
        | "sql" | "proto" | "idl" => "code",
        "txt" | "md" | "mdx" | "markdown" | "log" | "ini" | "cfg" | "conf" | "env" => "text",
        _ => "file",
    }
}

struct SelectionFooter {
    primary_action: String,
    primary_label: String,
    can_reveal: bool,
    can_preview: bool,
    can_copy_path: bool,
}

fn primary_action_label(kind: &str, action: &str) -> &'static str {
    match action {
        "complete_query" => "Open",
        "paste_text" => "Paste",
        "copy_text" if kind == "calc" => "Copy Result",
        "copy_text" => "Copy",
        "run_system" | "execute_plugin" => "Run",
        "open_url" if kind == "web" => "Search",
        "open_url" => "Open Link",
        "reveal" => "Reveal",
        "copy_path" => "Copy Path",
        _ => match kind {
            "app" => "Open App",
            "file" => "Open File",
            "folder" | "directory" => "Open Folder",
            "setting" => "Open Setting",
            "web" => "Search",
            "calc" => "Copy Result",
            "clipboard" => "Paste",
            "system" | "plugin" => "Run",
            _ => "Open",
        },
    }
}

fn selection_footer(item: &DisplayItem) -> SelectionFooter {
    let kind = item.kind.as_str();
    let action = item.primary_action.as_str();
    let has_path = !item.path.is_empty();
    let path_kind = matches!(kind, "app" | "file" | "folder" | "directory");
    let setting = kind == "setting";
    SelectionFooter {
        primary_action: item.primary_action.clone(),
        primary_label: primary_action_label(kind, action).to_string(),
        can_reveal: !setting && (item.can_reveal || (path_kind && has_path)),
        can_preview: has_path
            && (matches!(kind, "file" | "folder" | "directory")
                || clipboard_image_on_disk(kind, &item.path)),
        can_copy_path: !setting && (item.can_copy_path || (path_kind && has_path)),
    }
}

fn map_items(items: Vec<crate::runtime_bridge::SnapshotItem>) -> Vec<DisplayItem> {
    items
        .into_iter()
        .map(|item| {
            let icon_category =
                icon_category_for_item(&item.icon_key, &item.kind, &item.path, &item.title);
            let swatch = color_swatch(&item.icon_key, &item.badge);
            DisplayItem {
                id: item.id,
                title: item.title,
                subtitle: item.subtitle,
                kind: item.kind,
                icon_key: item.icon_key,
                icon_path: item.icon_path,
                icon_category,
                badge: item.badge,
                swatch,
                path: item.path,
                preview_text: item.preview_text,
                autocomplete: item.autocomplete,
                primary_action: item.primary_action,
                can_reveal: item.can_reveal,
                can_copy_path: item.can_copy_path,
                secondary_actions: map_secondary_displays(item.secondary_actions),
                control_kind: item.control_kind,
                control_checked: item.control_checked,
                control_value: item.control_value,
                control_options: item
                    .control_options
                    .into_iter()
                    .map(|choice| ControlChoiceDisplay {
                        value: choice.value,
                        label: choice.label,
                    })
                    .collect(),
            }
        })
        .collect()
}

fn map_secondary_displays(
    actions: Vec<crate::runtime_bridge::SecondaryActionSnapshot>,
) -> Vec<SecondaryActionDisplay> {
    actions
        .into_iter()
        .take(LEAP_LETTERS.len())
        .enumerate()
        .map(|(index, action)| SecondaryActionDisplay {
            letter: LEAP_LETTERS[index].to_string(),
            id: action.id,
            label: action.label,
            shortcut_hint: action.shortcut_hint,
            icon_key: action.icon_key,
            icon_path: action.icon_path,
            tooltip: action.tooltip,
        })
        .collect()
}

fn map_plugins(plugins: Vec<crate::runtime_bridge::PluginCard>) -> Vec<PluginDisplay> {
    plugins
        .into_iter()
        .map(|plugin| PluginDisplay {
            id: plugin.id,
            name: plugin.name,
            trigger: plugin.trigger,
            description: plugin.description,
            domains: plugin.domains,
            category: plugin.category,
            enabled: plugin.enabled,
        })
        .collect()
}

fn map_browser_sources(
    sources: Vec<crate::runtime_bridge::BrowserSourceCard>,
) -> Vec<BrowserSourceDisplay> {
    sources
        .into_iter()
        .map(|source| BrowserSourceDisplay {
            id: source.id,
            name: source.name,
            enabled: source.enabled,
        })
        .collect()
}

fn map_snippets(snippets: Vec<crate::runtime_bridge::SnippetCard>) -> Vec<SnippetDisplay> {
    snippets
        .into_iter()
        .map(|snippet| {
            let keywords_text = snippet.keywords.join(", ");
            let body_preview = snippet_body_preview(&snippet.body);
            SnippetDisplay {
                id: snippet.id,
                name: snippet.name,
                keywords: snippet.keywords,
                keywords_text,
                body: snippet.body,
                body_preview,
            }
        })
        .collect()
}

fn snippet_body_preview(body: &str) -> String {
    let mut preview = String::new();
    let mut pending_space = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            pending_space = !preview.is_empty();
            continue;
        }
        if pending_space {
            preview.push(' ');
            pending_space = false;
        }
        preview.push(ch);
        if preview.chars().count() >= 160 {
            preview.push('…');
            break;
        }
    }
    preview
}

fn parse_snippet_keywords(text: &str) -> Vec<String> {
    let mut keywords = Vec::new();
    for part in text.split(',') {
        let keyword = part.trim();
        if keyword.is_empty()
            || keywords
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(keyword))
        {
            continue;
        }
        keywords.push(keyword.to_string());
    }
    keywords
}

fn map_hotkeys(hotkeys: Vec<crate::runtime_bridge::PluginHotkeyCard>) -> Vec<PluginHotkeyDisplay> {
    hotkeys
        .into_iter()
        .map(|binding| PluginHotkeyDisplay {
            plugin_id: binding.plugin_id,
            label: binding.label,
            trigger: binding.trigger,
            shortcut: binding.shortcut,
            enabled: binding.enabled,
        })
        .collect()
}

fn map_preview_entries(
    entries: Vec<crate::runtime_bridge::PreviewDirEntrySnapshot>,
) -> Vec<PreviewDirEntryDisplay> {
    entries
        .into_iter()
        .map(|entry| PreviewDirEntryDisplay {
            icon_category: file_icon_category(&entry.name, entry.is_dir).to_string(),
            name: entry.name,
            path: entry.path,
            is_dir: entry.is_dir,
            meta: entry.meta,
        })
        .collect()
}

fn next_control_value(options: &[ControlChoiceDisplay], current: &str) -> String {
    if options.is_empty() {
        return String::new();
    }
    let next = options
        .iter()
        .position(|choice| choice.value == current)
        .map(|index| (index + 1) % options.len())
        .unwrap_or(0);
    options[next].value.clone()
}

#[draki_actions]
impl State {
    #[draki(on_mount, then = "apply_bootstrap")]
    pub fn init_runtime(&mut self) -> crate::runtime_bridge::BootstrapFuture {
        self.searching = true;
        crate::runtime_bridge::bootstrap_async()
    }

    pub fn apply_bootstrap(&mut self, snapshot: crate::runtime_bridge::BootstrapSnapshot) {
        self.active_hotkey = snapshot.active_hotkey;
        self.spotlight_conflict = snapshot.spotlight_conflict;
        self.spotlight_disabled_by_spark = snapshot.spotlight_disabled_by_spark;
        self.hotkey_guidance = snapshot.hotkey_guidance;
        self.show_onboarding = snapshot.show_onboarding;
        self.github_token_saved = snapshot.github_token_saved;
        self.vim_mode = crate::runtime_bridge::load_vim_mode();
        self.plugins = map_plugins(snapshot.plugins);
        self.plugin_hotkeys = map_hotkeys(snapshot.plugin_hotkeys);
        self.browser_sources = map_browser_sources(snapshot.browser_sources);
        self.snippets = map_snippets(snapshot.snippets);
        self.apply_search_snapshot(snapshot.search);
    }

    #[draki(then = "apply_search_results")]
    pub fn open_clipboard(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.show_settings = false;
        self.show_onboarding = false;
        self.clear_preview();
        self.set_query("cb ".to_string())
    }

    #[draki(
        on_plugin_event = "spark-host:refresh-summon",
        then = "apply_search_results"
    )]
    pub fn refresh_summon(&mut self) -> crate::runtime_bridge::SearchFuture {
        let explicit = crate::runtime_bridge::pending_summon_is_explicit();
        if !self.prepare_summon(explicit) {
            crate::runtime_bridge::discard_pending_summon();
            return crate::runtime_bridge::stale_search();
        }
        self.searching = true;
        crate::runtime_bridge::take_pending_summon_async()
    }

    fn prepare_summon(&mut self, explicit: bool) -> bool {
        self.vim_normal = false;
        self.show_cheatsheet = false;
        self.close_snippet_fill();
        if (self.show_settings || self.show_onboarding) && !explicit {
            self.summon_jump_armed = false;
            return false;
        }
        if explicit {
            self.show_settings = false;
            self.show_onboarding = false;
        }
        self.summon_jump_armed = true;
        true
    }

    #[draki(then = "apply_search_results")]
    pub fn set_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        self.keyword_expanded = false;
        self.commit_query(next)
    }

    /// Search-field edits. A collapsed alias only receives the text after the pill.
    #[draki(then = "apply_search_results")]
    pub fn set_query_input(&mut self, visible: String) -> crate::runtime_bridge::SearchFuture {
        if self.vim_normal {
            return crate::runtime_bridge::stale_search();
        }
        let canonical = if !self.keyword_expanded
            && collapsed_argument(&self.query, &self.trigger_kind, &self.trigger_keyword).is_some()
        {
            join_keyword(&self.trigger_keyword, &visible)
        } else {
            visible
        };
        self.keyword_expanded = false;
        self.commit_query(canonical)
    }

    /// Backspace on an empty collapsed field restores the alias, including its trailing space.
    #[draki(then = "apply_search_results")]
    pub fn exit_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.query_input.is_empty()
            && !self.trigger_keyword.is_empty()
            && self.trigger_keyword != "/"
            && self.trigger_keyword != "~"
            && self.trigger_kind != "none"
        {
            let restored = format!("{} ", self.trigger_keyword);
            self.keyword_expanded = true;
            self.clear_preview();
            return self.commit_query(restored);
        }
        crate::runtime_bridge::stale_search()
    }

    fn commit_query(&mut self, next: String) -> crate::runtime_bridge::SearchFuture {
        let (kind, label, keyword, placeholder) = preview_trigger(&next);
        let (kind, label, keyword, placeholder) = if kind == "none"
            && collapsed_argument(&next, &self.trigger_kind, &self.trigger_keyword).is_some()
        {
            (
                self.trigger_kind.clone(),
                self.trigger_label.clone(),
                self.trigger_keyword.clone(),
                self.trigger_placeholder.clone(),
            )
        } else {
            (
                kind.to_string(),
                label.to_string(),
                keyword.to_string(),
                placeholder.to_string(),
            )
        };
        if kind != self.trigger_kind {
            self.remember_current();
        }
        self.apply_resolved_chrome(&next, &kind, &label, &keyword, &placeholder);
        if self.trigger_kind != "files" {
            self.preview_open = false;
        }
        self.sync_nav_flags();
        self.searching = true;
        self.status_toast.clear();
        crate::runtime_bridge::search_async(next)
    }

    fn apply_resolved_chrome(
        &mut self,
        raw: &str,
        kind: &str,
        label: &str,
        keyword: &str,
        placeholder: &str,
    ) {
        let chrome = query_chrome(
            raw,
            kind,
            label,
            keyword,
            placeholder,
            self.keyword_expanded,
        );
        self.query = raw.to_string();
        self.query_input = chrome.input;
        self.trigger_kind = chrome.kind;
        self.trigger_label = chrome.label;
        self.trigger_keyword = chrome.keyword;
        self.trigger_placeholder = chrome.placeholder;
    }

    #[draki(then = "apply_preview")]
    pub fn apply_search_results(
        &mut self,
        snapshot: crate::runtime_bridge::SearchSnapshot,
    ) -> crate::runtime_bridge::PreviewFuture {
        self.apply_search_snapshot(snapshot);
        self.maybe_load_selected_preview(false)
    }

    pub fn apply_preview(&mut self, snapshot: crate::runtime_bridge::PreviewSnapshot) {
        if snapshot.stale {
            return;
        }
        self.preview_loading = false;
        self.preview_path = snapshot.path;
        self.preview_name = snapshot.name;
        self.preview_kind = snapshot.kind;
        self.preview_icon_category =
            file_icon_category(&self.preview_name, self.preview_kind == "directory").to_string();
        self.preview_language = snapshot.language;
        self.preview_summary = snapshot.summary;
        self.preview_markdown = snapshot.markdown;
        self.preview_truncated = snapshot.truncated;
        self.preview_entries = map_preview_entries(snapshot.entries);
        self.preview_image_path = snapshot.image_path;
        self.preview_width = snapshot.width;
        self.preview_height = snapshot.height;
        self.preview_page = snapshot.page;
        self.preview_page_count = snapshot.page_count;
        self.preview_duration_ms = snapshot.duration_ms;
        self.preview_duration_label = format_preview_duration(snapshot.duration_ms);
        self.overlay_clipboard_image();
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
    }

    #[draki(then = "apply_preview")]
    pub fn prev_preview_page(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.shift_preview_page(-1)
    }

    #[draki(then = "apply_preview")]
    pub fn next_preview_page(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.shift_preview_page(1)
    }

    fn shift_preview_page(&mut self, delta: i32) -> crate::runtime_bridge::PreviewFuture {
        let count = self.preview_page_count;
        if count == 0 || self.preview_path.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        let current = self.preview_page.clamp(1, count);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current.saturating_add(delta as u32)
        };
        let clamped = next.clamp(1, count);
        if clamped == self.preview_page {
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_page = clamped;
        self.preview_loading = true;
        crate::runtime_bridge::preview_file_page_async(self.preview_path.clone(), clamped)
    }

    pub fn quick_look_selected(&mut self) {
        let preview = self.preview_path.trim();
        let selected = self.selected_path.trim();
        let chosen = if self.preview_open && !preview.is_empty() {
            preview
        } else {
            selected
        };
        let _ = crate::runtime_bridge::quick_look_file(chosen);
    }

    #[draki(then = "apply_preview")]
    pub fn move_down(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.move_selection(1)
    }

    #[draki(then = "apply_preview")]
    pub fn move_up(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.move_selection(-1)
    }

    fn move_selection(&mut self, direction: i32) -> crate::runtime_bridge::PreviewFuture {
        let len = self.items.len();
        if len == 0 {
            return crate::runtime_bridge::stale_preview();
        }
        let previous = self.selected_index.min(len - 1);
        let geom = crate::results_scroll::current_geom();
        let next = crate::results_scroll::plan_arrow(previous, len, direction, geom.as_ref());
        if next == previous {
            return crate::runtime_bridge::stale_preview();
        }
        self.selected_index = next;
        self.sync_selection();
        if geom.is_some() {
            crate::results_scroll::reveal_index(next);
        }
        self.capture_visible_origin();
        self.maybe_load_selected_preview(false)
    }

    #[draki(then = "apply_preview")]
    pub fn select_index(&mut self, idx: usize) -> crate::runtime_bridge::PreviewFuture {
        if idx < self.items.len() {
            self.selected_index = idx;
            self.sync_selection();
            return self.maybe_load_selected_preview(false);
        }
        crate::runtime_bridge::stale_preview()
    }

    /// Explicitly opens the right-hand preview pane (folder contents or syntax-highlighted file)
    /// when pressing `→` / `⌘→` / `⌘P` on a file or directory.
    #[draki(then = "apply_preview")]
    pub fn preview_selected(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.selected_path.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_open = true;
        self.sync_nav_flags();
        self.maybe_load_selected_preview(true)
    }

    /// Opens a directory clicked inside the folder preview pane, or previews a clicked file.
    #[draki(then = "apply_search_results")]
    pub fn open_preview_dir(&mut self, path: String) -> crate::runtime_bridge::SearchFuture {
        let shortened = spark_core::files::shorten_home_path(&path);
        let next = if shortened.ends_with('/') {
            shortened
        } else {
            format!("{shortened}/")
        };
        self.remember_current();
        self.preview_open = true;
        self.set_query(next)
    }

    #[draki(then = "apply_preview")]
    pub fn preview_specific_file(&mut self, path: String) -> crate::runtime_bridge::PreviewFuture {
        self.preview_open = true;
        self.preview_loading = true;
        self.preview_path = path.clone();
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
        crate::runtime_bridge::load_preview_async(path)
    }

    /// Opens an ancestor from the path bar. Directories (trailing `/`) are browsed.
    /// A final file segment is selected when it is on screen, otherwise previewed.
    #[draki(then = "apply_search_results")]
    pub fn open_breadcrumb_path(&mut self, path: String) -> crate::runtime_bridge::SearchFuture {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        let directory =
            trimmed == "/" || trimmed == "~" || trimmed == "~/" || trimmed.ends_with('/');
        if directory {
            let next = if trimmed == "~" {
                "~/".to_string()
            } else {
                trimmed.to_string()
            };
            self.remember_current();
            self.preview_open = true;
            return self.set_query(next);
        }
        if let Some(index) = self.items.iter().position(|item| {
            !item.path.is_empty() && spark_core::files::equivalent_paths(&item.path, trimmed)
        }) {
            if index != self.selected_index {
                self.remember_current();
                self.selected_index = index;
                self.sync_selection();
            }
            self.preview_open = true;
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.preview_open = true;
        self.set_query(trimmed.to_string())
    }

    #[draki(then = "apply_action_feedback")]
    pub fn activate_selected(&mut self) -> crate::runtime_bridge::ActionFuture {
        let Some(item) = self.items.get(self.selected_index) else {
            return crate::runtime_bridge::idle_action("Nothing selected");
        };
        let id = item.id.clone();
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::activate_async(id)
    }

    pub fn apply_action_feedback(&mut self, feedback: crate::runtime_bridge::ActionFeedback) {
        if !feedback.snippet_fill_id.is_empty() {
            self.open_snippet_fill(&feedback);
        }
        if feedback.refresh {
            self.apply_search_snapshot(feedback.search);
        }
        if !feedback.toast.is_empty() {
            self.status_toast = feedback.toast;
        }
        self.searching = false;
    }

    pub fn set_snip_0(&mut self, value: String) {
        self.set_snippet_value(0, value);
    }

    pub fn set_snip_1(&mut self, value: String) {
        self.set_snippet_value(1, value);
    }

    pub fn set_snip_2(&mut self, value: String) {
        self.set_snippet_value(2, value);
    }

    pub fn set_snip_3(&mut self, value: String) {
        self.set_snippet_value(3, value);
    }

    pub fn set_snip_4(&mut self, value: String) {
        self.set_snippet_value(4, value);
    }

    pub fn set_snip_5(&mut self, value: String) {
        self.set_snippet_value(5, value);
    }

    pub fn submit_snippet_fill(&mut self) {
        if !self.show_snippet_fill {
            return;
        }
        self.refresh_snippet_fill_preview();
        let text = self.snippet_fill_preview.clone();
        let name = self.snippet_fill_name.clone();
        match crate::runtime_bridge::copy_text(&text) {
            Ok(()) => {
                self.status_toast = format!("Copied snippet: {name}");
                self.close_snippet_fill();
                crate::runtime_bridge::hide_launcher();
            }
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }

    fn open_snippet_fill(&mut self, feedback: &crate::runtime_bridge::ActionFeedback) {
        self.clear_snippet_slots();
        self.show_snippet_fill = true;
        self.snippet_fill_name = feedback.snippet_fill_name.clone();
        self.snippet_fill_body = feedback.snippet_fill_body.clone();
        self.snippet_fill_clipboard = feedback.snippet_fill_clipboard.clone();
        let mut count = 0;
        for field in feedback.snippet_fill_fields.iter().take(6) {
            self.assign_snippet_slot(count, field.index, field.label.clone(), field.value.clone());
            count += 1;
        }
        self.snippet_fill_count = count;
        self.refresh_snippet_fill_preview();
    }

    fn set_snippet_value(&mut self, slot: usize, value: String) {
        if slot >= self.snippet_fill_count {
            return;
        }
        match slot {
            0 => self.snip_value_0 = value,
            1 => self.snip_value_1 = value,
            2 => self.snip_value_2 = value,
            3 => self.snip_value_3 = value,
            4 => self.snip_value_4 = value,
            5 => self.snip_value_5 = value,
            _ => return,
        }
        self.refresh_snippet_fill_preview();
    }

    fn assign_snippet_slot(&mut self, slot: usize, index: u32, label: String, value: String) {
        match slot {
            0 => {
                self.snip_index_0 = index;
                self.snip_label_0 = label;
                self.snip_value_0 = value;
            }
            1 => {
                self.snip_index_1 = index;
                self.snip_label_1 = label;
                self.snip_value_1 = value;
            }
            2 => {
                self.snip_index_2 = index;
                self.snip_label_2 = label;
                self.snip_value_2 = value;
            }
            3 => {
                self.snip_index_3 = index;
                self.snip_label_3 = label;
                self.snip_value_3 = value;
            }
            4 => {
                self.snip_index_4 = index;
                self.snip_label_4 = label;
                self.snip_value_4 = value;
            }
            5 => {
                self.snip_index_5 = index;
                self.snip_label_5 = label;
                self.snip_value_5 = value;
            }
            _ => {}
        }
    }

    fn clear_snippet_slots(&mut self) {
        self.assign_snippet_slot(0, 0, String::new(), String::new());
        self.assign_snippet_slot(1, 0, String::new(), String::new());
        self.assign_snippet_slot(2, 0, String::new(), String::new());
        self.assign_snippet_slot(3, 0, String::new(), String::new());
        self.assign_snippet_slot(4, 0, String::new(), String::new());
        self.assign_snippet_slot(5, 0, String::new(), String::new());
    }

    fn close_snippet_fill(&mut self) {
        self.show_snippet_fill = false;
        self.snippet_fill_name.clear();
        self.snippet_fill_body.clear();
        self.snippet_fill_clipboard.clear();
        self.snippet_fill_preview.clear();
        self.snippet_fill_count = 0;
        self.clear_snippet_slots();
    }

    fn snippet_slot(&self, slot: usize) -> Option<(u32, String)> {
        if slot >= self.snippet_fill_count {
            return None;
        }
        match slot {
            0 => Some((self.snip_index_0, self.snip_value_0.clone())),
            1 => Some((self.snip_index_1, self.snip_value_1.clone())),
            2 => Some((self.snip_index_2, self.snip_value_2.clone())),
            3 => Some((self.snip_index_3, self.snip_value_3.clone())),
            4 => Some((self.snip_index_4, self.snip_value_4.clone())),
            5 => Some((self.snip_index_5, self.snip_value_5.clone())),
            _ => None,
        }
    }

    fn refresh_snippet_fill_preview(&mut self) {
        let mut values = HashMap::new();
        for slot in 0..self.snippet_fill_count.min(6) {
            if let Some((index, value)) = self.snippet_slot(slot) {
                values.insert(index, value);
            }
        }
        let clipboard = self.snippet_fill_clipboard.clone();
        let clip = if clipboard.is_empty() {
            None
        } else {
            Some(clipboard.as_str())
        };
        self.snippet_fill_preview = spark_plugins_builtin::render_snippet_with_values(
            &self.snippet_fill_body,
            &values,
            clip,
        );
    }

    /// Right-arrow drill handler (`→` / `⌘→`):
    /// Drills into an already-previewed directory (`~/Downloads/`) or a lazy sub-list
    /// (`Clipboard History →`, `Snippets →`, `AI Chat →`).
    #[draki(then = "apply_search_results")]
    pub fn drill_into_selected(&mut self) -> crate::runtime_bridge::SearchFuture {
        let Some(item) = self.items.get(self.selected_index).cloned() else {
            return crate::runtime_bridge::stale_search();
        };
        if !item.path.is_empty()
            && matches!(item.kind.as_str(), "folder" | "directory")
            && !item.autocomplete.is_empty()
        {
            self.remember_current();
            self.preview_open = true;
            return self.set_query(item.autocomplete);
        }
        if !item.path.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        if item.autocomplete.is_empty() || item.autocomplete == self.query {
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.set_query(item.autocomplete)
    }

    /// Left-arrow handler (`←` / `⌘←`):
    /// - Steps up one directory when browsing `/` or `~`
    /// - Or closes the preview pane if opened on a global search
    /// - Or returns from a sub-list (`cb `) back to the empty quick actions.
    #[draki(then = "apply_search_results")]
    pub fn step_back(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.trigger_kind == "files"
            && let Some(parent) = parent_browse_query(&self.query)
        {
            self.remember_current();
            return self.set_query(parent);
        }
        if self.preview_open && self.trigger_kind != "files" {
            self.clear_preview();
            return crate::runtime_bridge::stale_search();
        }
        if self.trigger_kind == "none" {
            return crate::runtime_bridge::stale_search();
        }
        self.remember_current();
        self.clear_preview();
        self.set_query(String::new())
    }

    pub fn reveal_selected_in_finder(&mut self) {
        let target = if !self.preview_path.is_empty() && self.preview_open {
            self.preview_path.clone()
        } else {
            self.selected_path.clone()
        };
        if target.is_empty() {
            self.status_toast = "Nothing to reveal".to_string();
            return;
        }
        match crate::runtime_bridge::reveal_path(&target) {
            Ok(()) => self.status_toast = "Revealed in Finder".to_string(),
            Err(err) => self.status_toast = format!("Reveal failed: {err}"),
        }
    }

    pub fn toggle_buffer_selected(&mut self) {
        let Some(item) = self.items.get(self.selected_index) else {
            return;
        };
        let kind = item.kind.as_str();
        if !matches!(kind, "file" | "folder" | "directory") || item.path.is_empty() {
            return;
        }
        let path = item.path.clone();
        let (toast, count) = crate::runtime_bridge::toggle_buffered_path(&path);
        self.buffer_count = count;
        self.status_toast = toast;
    }

    pub fn copy_selected_path(&mut self) {
        let text = if !self.preview_path.is_empty() && self.preview_open {
            self.preview_path.clone()
        } else if !self.selected_path.is_empty() {
            self.selected_path.clone()
        } else if let Some(item) = self.items.get(self.selected_index) {
            if !item.preview_text.is_empty() {
                item.preview_text.clone()
            } else if !item.subtitle.is_empty() {
                item.subtitle.clone()
            } else {
                item.title.clone()
            }
        } else {
            String::new()
        };
        if text.is_empty() {
            self.status_toast = "Nothing to copy".to_string();
            return;
        }
        match crate::runtime_bridge::copy_text(&text) {
            Ok(()) => {
                if self.selected_path.is_empty() && self.preview_path.is_empty() {
                    self.status_toast = format!("Copied: {text}");
                } else {
                    self.status_toast = format!("Copied path: {text}");
                }
            }
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }

    #[draki(then = "apply_search_results")]
    pub fn autocomplete_selected(&mut self) -> crate::runtime_bridge::SearchFuture {
        let next = self
            .items
            .get(self.selected_index)
            .map(|item| item.autocomplete.clone())
            .unwrap_or_default();
        if next.is_empty() || next == self.query {
            return crate::runtime_bridge::stale_search();
        }
        self.set_query(next)
    }

    #[draki(then = "apply_search_results")]
    pub fn handle_escape(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.show_snippet_fill {
            self.close_snippet_fill();
            return crate::runtime_bridge::stale_search();
        }
        if self.show_cheatsheet {
            self.show_cheatsheet = false;
            return crate::runtime_bridge::stale_search();
        }
        if self.show_settings || self.show_onboarding {
            self.show_settings = false;
            self.show_onboarding = false;
            return crate::runtime_bridge::stale_search();
        }
        if self.vim_mode && !self.vim_normal {
            self.vim_normal = true;
            self.capture_visible_origin();
            return crate::runtime_bridge::stale_search();
        }
        self.vim_normal = false;
        self.show_cheatsheet = false;
        crate::runtime_bridge::hide_launcher();
        crate::runtime_bridge::stale_search()
    }

    pub fn enter_insert(&mut self) {
        self.vim_normal = false;
        self.show_cheatsheet = false;
    }

    pub fn toggle_cheatsheet(&mut self) {
        if !self.vim_mode {
            return;
        }
        if !self.vim_normal && !self.show_cheatsheet {
            return;
        }
        self.show_cheatsheet = !self.show_cheatsheet;
    }

    pub fn toggle_vim_mode(&mut self) {
        self.vim_mode = !self.vim_mode;
        self.vim_normal = false;
        self.show_cheatsheet = false;
        if let Err(err) = crate::runtime_bridge::save_vim_mode(self.vim_mode) {
            self.status_toast = format!("Could not save Vim mode: {err}");
        }
    }

    #[draki(then = "apply_preview")]
    pub fn jump_visible_digit(&mut self, digit: usize) -> crate::runtime_bridge::PreviewFuture {
        if !(1..=9).contains(&digit) {
            return crate::runtime_bridge::stale_preview();
        }
        let index = self.visible_first_index.saturating_add(digit - 1);
        self.jump_to_index(index, true)
    }

    #[draki(then = "apply_preview")]
    pub fn jump_first(&mut self) -> crate::runtime_bridge::PreviewFuture {
        let future = self.jump_to_index(0, true);
        self.recompute_visible_edge(0);
        future
    }

    #[draki(then = "apply_preview")]
    pub fn jump_last(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.items.is_empty() {
            return crate::runtime_bridge::stale_preview();
        }
        let index = self.items.len() - 1;
        let future = self.jump_to_index(index, true);
        self.recompute_visible_edge(index);
        future
    }

    #[draki(then = "apply_search_results")]
    pub fn jump_back(&mut self) -> crate::runtime_bridge::SearchFuture {
        let here = self.current_jump_entry();
        let anchored = self.jump_list.get(self.jump_cursor) != Some(&here);
        let had_history = !self.jump_list.is_empty();
        if anchored {
            self.anchor_current();
            if !had_history {
                return crate::runtime_bridge::stale_search();
            }
        }
        if self.jump_cursor == 0 || self.jump_list.is_empty() {
            return crate::runtime_bridge::stale_search();
        }
        self.jump_cursor -= 1;
        let entry = self.jump_list[self.jump_cursor].clone();
        self.restore_jump(entry)
    }

    #[draki(then = "apply_search_results")]
    pub fn jump_forward(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.jump_cursor + 1 >= self.jump_list.len() {
            return crate::runtime_bridge::stale_search();
        }
        self.jump_cursor += 1;
        let entry = self.jump_list[self.jump_cursor].clone();
        self.restore_jump(entry)
    }

    #[draki(then = "apply_leap")]
    pub fn activate_leap_action(&mut self, slot: usize) -> crate::runtime_bridge::LeapFuture {
        crate::runtime_bridge::leap_action(self.activate_secondary(slot))
    }

    #[draki(then = "apply_action_feedback")]
    pub fn activate_secondary(&mut self, slot: usize) -> crate::runtime_bridge::ActionFuture {
        let Some(item) = self.items.get(self.selected_index) else {
            return crate::runtime_bridge::idle_action(String::new());
        };
        if self.selected_actions.get(slot).is_none() {
            return crate::runtime_bridge::idle_action(String::new());
        }
        let id = item.id.clone();
        crate::runtime_bridge::activate_secondary_async(id, slot)
    }

    #[draki(then = "apply_action_feedback")]
    pub fn activate_control(
        &mut self,
        item_id: String,
        value: String,
    ) -> crate::runtime_bridge::ActionFuture {
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::activate_control_async(item_id, value)
    }

    #[draki(then = "apply_leap")]
    pub fn vim_space(&mut self) -> crate::runtime_bridge::LeapFuture {
        let Some(item) = self.items.get(self.selected_index).cloned() else {
            return crate::runtime_bridge::leap_preview(self.toggle_preview_pane());
        };
        if item.control_kind.is_empty() {
            return crate::runtime_bridge::leap_preview(self.toggle_preview_pane());
        }
        let value = if item.control_kind == "choices" {
            next_control_value(&item.control_options, &item.control_value)
        } else {
            String::new()
        };
        if item.control_kind == "choices" && value.is_empty() {
            return crate::runtime_bridge::leap_preview(self.toggle_preview_pane());
        }
        self.status_toast = "Working…".to_string();
        crate::runtime_bridge::leap_action(crate::runtime_bridge::activate_control_async(
            item.id, value,
        ))
    }

    #[draki(then = "apply_preview")]
    pub fn apply_leap(
        &mut self,
        outcome: crate::runtime_bridge::LeapOutcome,
    ) -> crate::runtime_bridge::PreviewFuture {
        match outcome {
            crate::runtime_bridge::LeapOutcome::Idle => crate::runtime_bridge::stale_preview(),
            crate::runtime_bridge::LeapOutcome::Search(snapshot) => {
                self.apply_search_snapshot(snapshot);
                self.maybe_load_selected_preview(false)
            }
            crate::runtime_bridge::LeapOutcome::Preview(snapshot) => {
                self.apply_preview(snapshot);
                crate::runtime_bridge::stale_preview()
            }
            crate::runtime_bridge::LeapOutcome::Action(feedback) => {
                self.apply_action_feedback(feedback);
                self.maybe_load_selected_preview(false)
            }
        }
    }

    #[draki(then = "apply_leap")]
    pub fn expand_preview_or_drill(&mut self) -> crate::runtime_bridge::LeapFuture {
        if self.can_preview_right {
            let future = self.preview_selected();
            return Box::pin(
                async move { crate::runtime_bridge::LeapOutcome::Preview(future.await) },
            );
        }
        if self.can_drill_right {
            let future = self.drill_into_selected();
            return Box::pin(
                async move { crate::runtime_bridge::LeapOutcome::Search(future.await) },
            );
        }
        crate::runtime_bridge::leap_idle()
    }

    #[draki(then = "apply_search_results")]
    pub fn collapse_preview_or_parent(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.step_back()
    }

    #[draki(then = "apply_preview")]
    pub fn toggle_preview_pane(&mut self) -> crate::runtime_bridge::PreviewFuture {
        if self.preview_open {
            self.clear_preview();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_selected()
    }

    pub fn yank_selected(&mut self) {
        let Some(yanked) = self.selected_yank() else {
            self.status_toast = "Nothing to copy".to_string();
            return;
        };
        match crate::runtime_bridge::copy_text(&yanked.text) {
            Ok(()) => self.status_toast = yanked.toast,
            Err(err) => self.status_toast = format!("Copy failed: {err}"),
        }
    }

    #[draki(then = "apply_preview")]
    pub fn page_down(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.scroll_results_page(1, 1.0)
    }

    #[draki(then = "apply_preview")]
    pub fn page_up(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.scroll_results_page(-1, 1.0)
    }

    #[draki(then = "apply_preview")]
    pub fn half_page_down(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.scroll_results_page(1, 0.5)
    }

    #[draki(then = "apply_preview")]
    pub fn half_page_up(&mut self) -> crate::runtime_bridge::PreviewFuture {
        self.scroll_results_page(-1, 0.5)
    }

    pub fn scroll_preview_down(&mut self) {
        crate::results_scroll::scroll_preview_by(64.0);
    }

    pub fn scroll_preview_up(&mut self) {
        crate::results_scroll::scroll_preview_by(-64.0);
    }

    #[draki(then = "apply_search_results")]
    pub fn clear_trigger(&mut self) -> crate::runtime_bridge::SearchFuture {
        if self.trigger_kind == "none" {
            return crate::runtime_bridge::stale_search();
        }
        self.clear_preview();
        if self.trigger_kind == "files"
            && (self.trigger_keyword.is_empty()
                || self.trigger_keyword == "/"
                || self.trigger_keyword == "~")
        {
            return self.set_query(String::new());
        }
        self.set_query(strip_keyword(&self.query, &self.trigger_keyword))
    }

    pub fn toggle_settings(&mut self) {
        self.show_settings = !self.show_settings;
        if self.show_settings {
            self.show_onboarding = false;
        }
    }

    #[draki(then = "apply_search_results")]
    pub fn toggle_plugin(&mut self, plugin_id: String) -> crate::runtime_bridge::SearchFuture {
        let next_enabled = self
            .plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .map(|plugin| !plugin.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_plugin(&plugin_id, next_enabled) {
            Ok(cards) => {
                self.plugins = map_plugins(cards);
                self.status_toast = if next_enabled {
                    format!("Enabled {plugin_id}")
                } else {
                    format!("Disabled {plugin_id}")
                };
                crate::runtime_bridge::search_async(self.query.clone())
            }
            Err(err) => {
                self.status_toast = format!("Could not update plugin: {err}");
                crate::runtime_bridge::stale_search()
            }
        }
    }

    pub fn toggle_plugin_hotkey(&mut self, plugin_id: String) {
        let next_enabled = self
            .plugin_hotkeys
            .iter()
            .find(|binding| binding.plugin_id == plugin_id)
            .map(|binding| !binding.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_plugin_hotkey(&plugin_id, next_enabled) {
            Ok(cards) => {
                self.plugin_hotkeys = map_hotkeys(cards);
                self.status_toast = if next_enabled {
                    format!("Enabled {plugin_id} hotkey (restart to bind)")
                } else {
                    format!("Disabled {plugin_id} hotkey")
                };
            }
            Err(err) => self.status_toast = format!("Could not update hotkey: {err}"),
        }
    }

    pub fn open_keyboard_settings(&mut self) {
        match crate::runtime_bridge::open_keyboard_settings() {
            Ok(view) => self.apply_hotkey_view(view, "Opened Keyboard settings".to_string()),
            Err(err) => self.status_toast = format!("Could not open Keyboard settings: {err}"),
        }
    }

    pub fn disable_spotlight_and_bind_cmd_space(&mut self) {
        match crate::runtime_bridge::disable_spotlight_and_bind_cmd_space() {
            Ok(view) => {
                self.apply_hotkey_view(
                    view,
                    "Cmd+Space saved. Restart Spark to bind it.".to_string(),
                );
                self.show_onboarding = false;
            }
            Err(err) => self.status_toast = format!("Could not disable Spotlight: {err}"),
        }
    }

    pub fn restore_spotlight_hotkey(&mut self) {
        match crate::runtime_bridge::restore_spotlight_hotkey() {
            Ok(view) => self.apply_hotkey_view(view, "Spotlight hotkey restored".to_string()),
            Err(err) => self.status_toast = format!("Could not restore Spotlight: {err}"),
        }
    }

    pub fn choose_custom_hotkey(&mut self, shortcut: String) {
        match crate::runtime_bridge::choose_custom_hotkey(&shortcut) {
            Ok(view) => {
                self.apply_hotkey_view(
                    view,
                    format!("Hotkey saved as {shortcut}. Restart Spark to bind it."),
                );
                self.show_onboarding = false;
            }
            Err(err) => self.status_toast = format!("Hotkey not applied: {err}"),
        }
    }

    pub fn dismiss_onboarding(&mut self) {
        match crate::runtime_bridge::dismiss_onboarding() {
            Ok(view) => {
                self.apply_hotkey_view(view, String::new());
                self.show_onboarding = false;
            }
            Err(err) => {
                self.show_onboarding = false;
                self.status_toast = format!("Could not save onboarding choice: {err}");
            }
        }
    }

    pub fn toggle_browser_source(&mut self, source_id: String) {
        let next_enabled = self
            .browser_sources
            .iter()
            .find(|source| source.id == source_id)
            .map(|source| !source.enabled)
            .unwrap_or(true);
        match crate::runtime_bridge::toggle_browser_source(&source_id, next_enabled) {
            Ok(cards) => {
                self.browser_sources = map_browser_sources(cards);
                self.status_toast = if next_enabled {
                    format!("Enabled {source_id}")
                } else {
                    format!("Disabled {source_id}")
                };
            }
            Err(err) => self.status_toast = format!("Could not update browser source: {err}"),
        }
    }

    pub fn set_snippet_name(&mut self, value: String) {
        self.snippet_name = value;
    }

    pub fn set_snippet_keywords(&mut self, value: String) {
        self.snippet_keywords = value;
    }

    pub fn set_snippet_body(&mut self, value: String) {
        self.snippet_body = value;
    }

    pub fn edit_snippet(&mut self, id: String) {
        let Some(snippet) = self.snippets.iter().find(|snippet| snippet.id == id) else {
            self.status_toast = format!("Snippet {id} was not found");
            return;
        };
        self.snippet_id = snippet.id.clone();
        self.snippet_name = snippet.name.clone();
        self.snippet_keywords = snippet.keywords_text.clone();
        self.snippet_body = snippet.body.clone();
    }

    pub fn clear_snippet_draft(&mut self) {
        self.snippet_id.clear();
        self.snippet_name.clear();
        self.snippet_keywords.clear();
        self.snippet_body.clear();
    }

    pub fn append_snippet_token(&mut self, token: String) {
        if token.is_empty() {
            return;
        }
        let needs_space = self
            .snippet_body
            .chars()
            .next_back()
            .is_some_and(|ch| !ch.is_whitespace());
        if needs_space {
            self.snippet_body.push(' ');
        }
        self.snippet_body.push_str(&token);
    }

    pub fn save_snippet(&mut self) {
        let name = self.snippet_name.trim().to_string();
        let body = self.snippet_body.trim().to_string();
        if name.is_empty() || body.is_empty() {
            self.status_toast = "Snippet name and body are required".to_string();
            return;
        }
        let id = {
            let trimmed = self.snippet_id.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };
        let keywords = parse_snippet_keywords(&self.snippet_keywords);
        match crate::runtime_bridge::save_snippet(id, name, keywords, body) {
            Ok(entries) => self.finish_snippet_save(entries),
            Err(err) => self.status_toast = format!("Could not save snippet: {err}"),
        }
    }

    pub fn delete_snippet(&mut self, id: String) {
        match crate::runtime_bridge::delete_snippet(&id) {
            Ok(entries) => self.finish_snippet_delete(&id, entries),
            Err(err) => self.status_toast = format!("Could not delete snippet: {err}"),
        }
    }

    pub fn open_snippets_file(&mut self) {
        match crate::runtime_bridge::open_snippets_file() {
            Ok(()) => self.status_toast = "Opened snippets.json".to_string(),
            Err(err) => self.status_toast = format!("Could not open snippets.json: {err}"),
        }
    }

    fn finish_snippet_save(&mut self, entries: Vec<crate::runtime_bridge::SnippetCard>) {
        self.snippets = map_snippets(entries);
        self.clear_snippet_draft();
        self.status_toast = "Snippet saved".to_string();
    }

    fn finish_snippet_delete(
        &mut self,
        id: &str,
        entries: Vec<crate::runtime_bridge::SnippetCard>,
    ) {
        self.snippets = map_snippets(entries);
        if self.snippet_id == id {
            self.clear_snippet_draft();
        }
        self.status_toast = "Snippet deleted".to_string();
    }

    pub fn save_github_token(&mut self, token: String) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            self.status_toast = "GitHub token is empty".to_string();
            return;
        }
        match crate::runtime_bridge::save_github_token(trimmed) {
            Ok(()) => {
                self.github_token_saved = true;
                self.status_toast = "GitHub token saved".to_string();
            }
            Err(err) => self.status_toast = format!("Could not save token: {err}"),
        }
    }

    #[draki(then = "apply_search_results")]
    pub fn reload_index(&mut self) -> crate::runtime_bridge::SearchFuture {
        self.searching = true;
        self.status_toast = "Reloading apps…".to_string();
        let query = self.query.clone();
        crate::runtime_bridge::reload_and_search(query)
    }

    fn apply_search_snapshot(&mut self, snapshot: crate::runtime_bridge::SearchSnapshot) {
        if snapshot.stale {
            self.summon_jump_armed = false;
            if self.jump_nav {
                self.jump_nav = false;
                self.pending_jump_id.clear();
            }
            if self.query.is_empty() {
                self.searching = false;
            }
            return;
        }
        let previous_jump = self.current_jump_entry();
        let previous_query = self.query.clone();
        let previous_ids: Vec<String> = self.items.iter().map(|item| item.id.clone()).collect();
        let previous_index = self.selected_index;
        let previous_id = previous_ids.get(previous_index).cloned();
        self.apply_resolved_chrome(
            &snapshot.query,
            &snapshot.trigger_kind,
            &snapshot.trigger_label,
            &snapshot.trigger_keyword,
            &snapshot.trigger_placeholder,
        );
        self.items = map_items(snapshot.items);
        self.plugins = map_plugins(snapshot.plugins);
        self.searching = false;
        let preserved_index =
            previous_id.and_then(|id| self.items.iter().position(|item| item.id == id));
        let pinned_index = Self::matched_select_index(&snapshot.select_path, &self.items);
        if let Some(index) = pinned_index {
            self.selected_index = index;
        } else {
            self.selected_index = preserved_index.unwrap_or(0);
        }
        if !self.pending_jump_id.is_empty() {
            let id = std::mem::take(&mut self.pending_jump_id);
            if let Some(index) = self.items.iter().position(|item| item.id == id) {
                self.selected_index = index;
            }
        }
        self.status_toast = snapshot.status_hint;
        self.buffer_count = snapshot.buffer_count;
        self.sync_selection();
        let list_changed = previous_ids.len() != self.items.len()
            || previous_ids
                .iter()
                .zip(self.items.iter())
                .any(|(previous, item)| previous != &item.id);
        let follow = if let Some(index) = pinned_index {
            crate::results_scroll::ResultsFollow::Reveal(index)
        } else {
            crate::results_scroll::plan_results_follow(
                list_changed,
                preserved_index.is_some(),
                previous_index,
                self.selected_index,
            )
        };
        crate::results_scroll::follow_results(follow);
        if self.trigger_kind == "files" && !self.selected_path.is_empty() {
            self.preview_open = true;
        } else if self.selected_path.is_empty() {
            self.clear_preview();
        }
        self.sync_nav_flags();
        if self.summon_jump_armed {
            self.summon_jump_armed = false;
            if !self.jump_nav
                && (self.query != previous_query || self.current_jump_entry() != previous_jump)
            {
                self.push_past_location(previous_jump);
            }
        }
        self.jump_nav = false;
        self.capture_visible_origin();
    }

    fn maybe_load_selected_preview(&mut self, force: bool) -> crate::runtime_bridge::PreviewFuture {
        if self.selected_path.is_empty() {
            self.clear_preview();
            return crate::runtime_bridge::stale_preview();
        }
        let should_preview = force || self.preview_open || self.trigger_kind == "files";
        if !should_preview {
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_open = true;
        if !force && self.preview_path == self.selected_path && !self.preview_loading {
            self.sync_nav_flags();
            return crate::runtime_bridge::stale_preview();
        }
        self.preview_loading = true;
        self.preview_path = self.selected_path.clone();
        if let Some(item) = self.items.get(self.selected_index) {
            self.preview_name = item.title.clone();
            self.preview_kind = if matches!(item.kind.as_str(), "folder" | "directory") {
                "directory".to_string()
            } else if clipboard_image_on_disk(&item.kind, &item.path) {
                "image".to_string()
            } else {
                "code".to_string()
            };
            if clipboard_image_on_disk(&item.kind, &item.path) {
                self.preview_image_path = item.path.clone();
                if self.preview_markdown.trim().is_empty() && !item.preview_text.trim().is_empty() {
                    self.preview_markdown = item.preview_text.clone();
                }
            }
            self.preview_icon_category = if item.icon_category.is_empty() {
                file_icon_category(
                    &item.title,
                    matches!(item.kind.as_str(), "folder" | "directory"),
                )
                .to_string()
            } else {
                item.icon_category.clone()
            };
        }
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
        crate::runtime_bridge::load_preview_async(self.selected_path.clone())
    }

    fn overlay_clipboard_image(&mut self) {
        if !clipboard_image_on_disk(&self.selected_kind, &self.selected_path)
            && !clipboard_image_on_disk(&self.selected_kind, &self.preview_path)
        {
            return;
        }
        let disk = if std::path::Path::new(self.preview_path.trim()).is_file() {
            self.preview_path.clone()
        } else {
            self.selected_path.clone()
        };
        if self.preview_image_path.is_empty() {
            self.preview_image_path = disk;
            self.preview_kind = "image".to_string();
        }
        if self.preview_markdown.trim().is_empty() && !self.selected_preview.trim().is_empty() {
            self.preview_markdown = self.selected_preview.clone();
        }
    }

    fn clear_preview(&mut self) {
        self.preview_open = false;
        self.preview_loading = false;
        self.preview_path.clear();
        self.preview_name.clear();
        self.preview_kind.clear();
        self.preview_icon_category.clear();
        self.preview_language.clear();
        self.preview_summary.clear();
        self.preview_markdown.clear();
        self.preview_truncated = false;
        self.preview_entries.clear();
        self.preview_image_path.clear();
        self.preview_width = 0;
        self.preview_height = 0;
        self.preview_page = 0;
        self.preview_page_count = 0;
        self.preview_duration_ms = 0;
        self.preview_duration_label.clear();
        self.can_quick_look = false;
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
    }

    fn sync_selection(&mut self) {
        if self.items.is_empty() {
            self.selected_index = 0;
            self.clear_selected_details();
            self.sync_nav_flags();
            self.refresh_path_breadcrumbs();
            return;
        }
        if self.selected_index >= self.items.len() {
            self.selected_index = self.items.len() - 1;
        }
        let (
            path,
            preview,
            kind,
            autocomplete,
            action,
            label,
            can_reveal,
            can_preview,
            can_copy_path,
            secondary,
            control_kind,
        ) = {
            let item = &self.items[self.selected_index];
            let footer = selection_footer(item);
            (
                item.path.clone(),
                item.preview_text.clone(),
                item.kind.clone(),
                item.autocomplete.clone(),
                footer.primary_action,
                footer.primary_label,
                footer.can_reveal,
                footer.can_preview,
                footer.can_copy_path,
                item.secondary_actions.clone(),
                item.control_kind.clone(),
            )
        };
        self.selected_path = path;
        self.selected_preview = preview;
        self.selected_kind = kind;
        self.selected_autocomplete = autocomplete;
        self.selected_primary_action = action;
        self.selected_primary_label = label;
        self.selected_can_reveal = can_reveal;
        self.selected_can_preview = can_preview;
        self.selected_can_copy_path = can_copy_path;
        self.selected_actions = secondary;
        self.selected_control_kind = control_kind;
        self.sync_nav_flags();
        self.refresh_path_breadcrumbs();
    }

    fn refresh_path_breadcrumbs(&mut self) {
        let (path, kind, name) = if !self.preview_path.is_empty() {
            (
                self.preview_path.clone(),
                self.preview_kind.clone(),
                self.preview_name.clone(),
            )
        } else {
            (
                self.selected_path.clone(),
                self.selected_kind.clone(),
                String::new(),
            )
        };
        let last_is_file = displayed_path_is_file(&path, &kind, &name);
        self.path_breadcrumbs = build_path_breadcrumbs(&path, last_is_file);
    }

    fn matched_select_index(select_path: &Option<String>, items: &[DisplayItem]) -> Option<usize> {
        let path = select_path.as_deref().filter(|path| !path.is_empty())?;
        items.iter().position(|item| {
            !item.path.is_empty() && spark_core::files::equivalent_paths(&item.path, path)
        })
    }

    fn clear_selected_details(&mut self) {
        self.selected_path.clear();
        self.selected_preview.clear();
        self.selected_kind.clear();
        self.selected_autocomplete.clear();
        self.selected_primary_action.clear();
        self.selected_primary_label.clear();
        self.selected_can_reveal = false;
        self.selected_can_preview = false;
        self.selected_can_copy_path = false;
        self.selected_actions.clear();
        self.selected_control_kind.clear();
    }

    fn sync_nav_flags(&mut self) {
        let has_path = !self.selected_path.is_empty();
        let preview_matches = self.preview_open && self.preview_path == self.selected_path;
        self.can_preview_right = has_path && !preview_matches;
        self.can_drill_right = (has_path
            && matches!(self.selected_kind.as_str(), "folder" | "directory")
            && preview_matches
            && !self.selected_autocomplete.is_empty())
            || (!has_path && self.query_input.is_empty() && !self.selected_autocomplete.is_empty());
        self.can_step_left = self.preview_open
            || (self.trigger_kind == "files" && parent_browse_query(&self.query).is_some())
            || (self.query_input.is_empty() && self.trigger_kind != "none");
        self.can_quick_look =
            self.preview_open && std::path::Path::new(self.preview_path.trim()).is_file();
        self.rebuild_leap_actions();
    }

    fn rebuild_leap_actions(&mut self) {
        self.leap_actions = self
            .selected_actions
            .iter()
            .take(LEAP_LETTERS.len())
            .enumerate()
            .map(|(index, action)| LeapActionDisplay {
                letter: LEAP_LETTERS[index].to_string(),
                label: action.label.clone(),
                hint: format!("⌥{}", index + 1),
                test_id: format!("spark-secondary-{}", index + 1),
                action: "secondary".to_string(),
            })
            .collect();
    }

    fn capture_visible_origin(&mut self) {
        if !(crate::results_scroll::results_geom_ready()) {
            return;
        }
        self.visible_first_index = crate::results_scroll::first_visible_index();
    }

    fn recompute_visible_edge(&mut self, index: usize) {
        let len = self.items.len();
        if len == 0 {
            self.visible_first_index = 0;
            return;
        }
        if crate::results_scroll::results_geom_ready() {
            self.visible_first_index = crate::results_scroll::first_visible_index().min(len - 1);
        } else {
            self.visible_first_index = index.min(len - 1);
        }
    }

    fn scroll_results_page(
        &mut self,
        direction: i32,
        fraction: f32,
    ) -> crate::runtime_bridge::PreviewFuture {
        let len = self.items.len();
        if len == 0 {
            return crate::runtime_bridge::stale_preview();
        }
        let next = if let Some(plan) =
            crate::results_scroll::apply_results_page(direction, fraction)
        {
            self.visible_first_index = plan.visible_first.min(len - 1);
            plan.selected.min(len - 1)
        } else {
            let rows = if fraction < 1.0 {
                HALF_PAGE_ROWS
            } else {
                FULL_PAGE_ROWS
            };
            let delta = if direction < 0 {
                -(rows as i32)
            } else {
                rows as i32
            };
            let index = (self.selected_index as i32 + delta).clamp(0, (len - 1) as i32) as usize;
            self.visible_first_index = index;
            index
        };
        if next != self.selected_index {
            self.selected_index = next;
            self.sync_selection();
            crate::results_scroll::reveal_index(next);
        }
        self.maybe_load_selected_preview(false)
    }

    fn jump_to_index(
        &mut self,
        index: usize,
        record: bool,
    ) -> crate::runtime_bridge::PreviewFuture {
        if index >= self.items.len() {
            return crate::runtime_bridge::stale_preview();
        }
        if record && index != self.selected_index {
            self.remember_current();
        }
        self.selected_index = index;
        self.sync_selection();
        crate::results_scroll::reveal_index(index);
        self.capture_visible_origin();
        self.maybe_load_selected_preview(false)
    }

    fn current_jump_entry(&self) -> JumpEntry {
        JumpEntry {
            query: self.query.clone(),
            selected_id: self
                .items
                .get(self.selected_index)
                .map(|item| item.id.clone())
                .unwrap_or_default(),
        }
    }

    fn remember_current(&mut self) {
        if self.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if self.jump_cursor < self.jump_list.len() {
            self.jump_list.truncate(self.jump_cursor + 1);
        }
        if self.jump_list.last() == Some(&here) {
            self.jump_cursor = self.jump_list.len().saturating_sub(1);
            return;
        }
        self.jump_list.push(here);
        self.trim_jump_list();
        self.jump_cursor = self.jump_list.len().saturating_sub(1);
    }

    fn anchor_current(&mut self) {
        if self.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if self.jump_list.get(self.jump_cursor) == Some(&here) {
            return;
        }
        if self.jump_cursor < self.jump_list.len() {
            self.jump_list.truncate(self.jump_cursor + 1);
        }
        if self.jump_list.last() != Some(&here) {
            self.jump_list.push(here);
            self.trim_jump_list();
        }
        self.jump_cursor = self.jump_list.len().saturating_sub(1);
    }

    fn push_past_location(&mut self, past: JumpEntry) {
        if self.jump_nav {
            return;
        }
        let here = self.current_jump_entry();
        if past == here {
            return;
        }
        if self.jump_cursor < self.jump_list.len() {
            self.jump_list.truncate(self.jump_cursor + 1);
        }
        if self.jump_list.last() != Some(&past) {
            self.jump_list.push(past);
        }
        if self.jump_list.last() != Some(&here) {
            self.jump_list.push(here);
        }
        self.trim_jump_list();
        self.jump_cursor = self.jump_list.len().saturating_sub(1);
    }

    fn trim_jump_list(&mut self) {
        if self.jump_list.len() <= JUMP_LIMIT {
            return;
        }
        let drop_count = self.jump_list.len() - JUMP_LIMIT;
        self.jump_list.drain(0..drop_count);
        self.jump_cursor = self.jump_cursor.saturating_sub(drop_count);
    }

    fn restore_jump(&mut self, entry: JumpEntry) -> crate::runtime_bridge::SearchFuture {
        if entry.query == self.query {
            self.pending_jump_id.clear();
            if let Some(index) = self
                .items
                .iter()
                .position(|item| item.id == entry.selected_id)
            {
                self.selected_index = index;
                self.sync_selection();
                crate::results_scroll::reveal_index(index);
                self.capture_visible_origin();
            }
            return crate::runtime_bridge::stale_search();
        }
        self.pending_jump_id = entry.selected_id;
        self.jump_nav = true;
        self.set_query(entry.query)
    }

    fn selected_yank(&self) -> Option<crate::runtime_bridge::YankedValue> {
        let item = self.items.get(self.selected_index)?;
        crate::runtime_bridge::yank_selected_value(&crate::runtime_bridge::YankSource {
            kind: &item.kind,
            title: &item.title,
            subtitle: &item.subtitle,
            path: &item.path,
            preview_text: &item.preview_text,
            badge: &item.badge,
            icon_key: &item.icon_key,
        })
    }

    fn apply_hotkey_view(&mut self, view: crate::runtime_bridge::HotkeyView, toast: String) {
        self.active_hotkey = view.active_hotkey;
        self.spotlight_conflict = view.spotlight_conflict;
        self.spotlight_disabled_by_spark = view.spotlight_disabled_by_spark;
        self.hotkey_guidance = view.hotkey_guidance;
        if !view.show_onboarding {
            self.show_onboarding = false;
        }
        if !toast.is_empty() {
            self.status_toast = toast;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_collapses_keyword_and_backspace_restores_alias() {
        let google = query_chrome("gg ", "google", "Google", "gg", "Search Google", false);
        assert_eq!(google.input, "");
        assert_eq!(google.kind, "google");
        assert_eq!(google.keyword, "gg");

        let typed = query_chrome("gg rust", "google", "Google", "gg", "Search Google", false);
        assert_eq!(typed.input, "rust");
        assert_eq!(join_keyword(&typed.keyword, &typed.input), "gg rust");

        let bare = query_chrome("gg", "google", "Google", "gg", "Search Google", false);
        assert_eq!(bare.input, "gg");
        assert_eq!(bare.kind, "none");

        let restored = query_chrome("gg ", "google", "Google", "gg", "Search Google", true);
        assert_eq!(restored.input, "gg ");
        assert_eq!(restored.kind, "none");

        let duck = query_chrome(
            "ddg privacy",
            "duckduckgo",
            "DuckDuckGo",
            "ddg",
            "Search DuckDuckGo",
            false,
        );
        assert_eq!(duck.input, "privacy");
        assert_eq!(duck.kind, "duckduckgo");
    }

    #[test]
    fn path_queries_stay_in_the_field() {
        let rooted = query_chrome("/", "files", "Files", "/", "Search files", false);
        assert_eq!(rooted.input, "/");
        assert_eq!(rooted.kind, "files");
        let home = query_chrome("~/", "files", "Files", "~", "Search files", false);
        assert_eq!(home.input, "~/");
        assert_eq!(home.kind, "files");
    }

    #[test]
    fn selected_footer_follows_the_current_item() {
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![
            footer_item(
                "app",
                "app",
                "open_path",
                "/Applications/Safari.app",
                true,
                true,
                "",
            ),
            footer_item(
                "file",
                "file",
                "open_path",
                "/tmp/notes.txt",
                true,
                true,
                "",
            ),
            footer_item(
                "dir",
                "folder",
                "open_path",
                "/tmp/Docs",
                true,
                true,
                "/tmp/Docs/",
            ),
            footer_item(
                "setting",
                "setting",
                "open_path",
                "/System/Library/PreferencePanes/Dock.prefPane",
                true,
                true,
                "",
            ),
            footer_item("web", "web", "open_url", "", false, false, ""),
            footer_item("calc", "calc", "copy_text", "", false, false, "4"),
            footer_item("clip", "clipboard", "paste_text", "", false, false, ""),
            footer_item(
                "trigger",
                "plugin",
                "complete_query",
                "",
                false,
                false,
                "gh ",
            ),
            footer_item("sys", "system", "run_system", "", false, false, ""),
            footer_item(
                "plugin",
                "plugin",
                "execute_plugin",
                "/Users/me/project",
                true,
                true,
                "",
            ),
            footer_item("link", "plugin", "open_url", "", false, false, ""),
        ]));

        assert_footer(&state, "app", "open_path", "Open App", true, false, true);
        assert!(!state.can_drill_right);

        drop(state.move_down());
        assert_footer(&state, "file", "open_path", "Open File", true, true, true);
        state.preview_open = true;
        state.preview_path = state.selected_path.clone();
        state.sync_nav_flags();
        assert!(state.selected_can_preview);
        assert!(!state.can_preview_right);
        state.preview_open = false;
        state.preview_path.clear();
        state.sync_nav_flags();
        assert!(state.can_preview_right);

        drop(state.move_down());
        assert_footer(
            &state,
            "folder",
            "open_path",
            "Open Folder",
            true,
            true,
            true,
        );
        assert!(!state.can_drill_right);

        drop(state.select_index(3));
        assert_footer(
            &state,
            "setting",
            "open_path",
            "Open Setting",
            false,
            false,
            false,
        );

        drop(state.select_index(4));
        assert_footer(&state, "web", "open_url", "Search", false, false, false);

        drop(state.move_down());
        assert_footer(
            &state,
            "calc",
            "copy_text",
            "Copy Result",
            false,
            false,
            false,
        );

        drop(state.move_down());
        assert_footer(
            &state,
            "clipboard",
            "paste_text",
            "Paste",
            false,
            false,
            false,
        );

        drop(state.move_down());
        assert_footer(
            &state,
            "plugin",
            "complete_query",
            "Open",
            false,
            false,
            false,
        );
        assert!(state.can_drill_right);
        assert!(state.query_input.is_empty());

        drop(state.move_down());
        assert_footer(&state, "system", "run_system", "Run", false, false, false);
        assert!(!state.can_drill_right);

        drop(state.move_down());
        assert_footer(&state, "plugin", "execute_plugin", "Run", true, false, true);

        drop(state.move_down());
        assert_footer(
            &state,
            "plugin",
            "open_url",
            "Open Link",
            false,
            false,
            false,
        );
        drop(state.move_down());
        assert_eq!(state.selected_primary_label, "Open Link");

        drop(state.move_up());
        assert_footer(&state, "plugin", "execute_plugin", "Run", true, false, true);

        drop(state.select_index(99));
        assert_eq!(state.selected_primary_label, "Run");

        drop(state.select_index(0));
        assert_footer(&state, "app", "open_path", "Open App", true, false, true);
        drop(state.move_up());
        assert_eq!(state.selected_index, 0);
        assert_eq!(state.selected_primary_label, "Open App");

        state.apply_search_snapshot(footer_snapshot(Vec::new()));
        assert!(state.items.is_empty());
        assert_eq!(state.selected_index, 0);
        assert!(state.selected_kind.is_empty());
        assert!(state.selected_path.is_empty());
        assert!(state.selected_primary_action.is_empty());
        assert!(state.selected_primary_label.is_empty());
        assert!(!state.selected_can_reveal);
        assert!(!state.selected_can_preview);
        assert!(!state.selected_can_copy_path);
        assert!(!state.can_drill_right);
        assert!(!state.can_preview_right);
    }

    #[test]
    fn apply_search_snapshot_reveals_the_finder_selection() {
        crate::results_scroll::clear_results_follow();
        let mut state = State::default();
        let mut snapshot = footer_snapshot(vec![
            footer_item("a", "file", "open_path", "/tmp/a.txt", true, true, ""),
            footer_item("b", "folder", "open_path", "/tmp/b", true, true, "/tmp/b/"),
            footer_item("c", "file", "open_path", "/tmp/c.txt", true, true, ""),
        ]);
        snapshot.select_path = Some("/tmp/c.txt/".to_string());
        snapshot.trigger_kind = "files".to_string();
        snapshot.trigger_keyword = "/".to_string();
        state.apply_search_snapshot(snapshot);
        assert_eq!(state.selected_index, 2);
        assert_eq!(state.selected_path, "/tmp/c.txt");
        assert_eq!(
            crate::results_scroll::take_results_follow(),
            Some(crate::results_scroll::ResultsFollow::Reveal(2))
        );
    }

    #[test]
    fn refresh_summon_keeps_settings_open_for_a_plain_summon() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        crate::runtime_bridge::stage_plain_summon_for_test();
        let mut state = State {
            show_settings: true,
            show_onboarding: true,
            query: "keep-me".to_string(),
            query_input: "keep-me".to_string(),
            ..State::default()
        };
        let future = state.refresh_summon();
        assert!(state.show_settings);
        assert!(state.show_onboarding);
        assert_eq!(state.query, "keep-me");
        let snapshot = poll_search(future);
        assert!(snapshot.stale);
        assert!(state.show_settings);
        assert!(state.show_onboarding);
        assert_eq!(state.query, "keep-me");
    }

    #[test]
    fn explicit_trigger_refresh_leaves_settings_and_beats_finder() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        crate::runtime_bridge::stage_explicit_summon_for_test("cb ");
        let mut state = State {
            show_settings: true,
            show_onboarding: true,
            query: "keep-me".to_string(),
            ..State::default()
        };
        let future = state.refresh_summon();
        assert!(!state.show_settings);
        assert!(!state.show_onboarding);
        let snapshot = poll_search(future);
        assert!(!snapshot.stale);
        assert_eq!(snapshot.query, "cb ");
        assert!(snapshot.select_path.is_none());
    }

    fn poll_search(
        future: crate::runtime_bridge::SearchFuture,
    ) -> crate::runtime_bridge::SearchSnapshot {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("search test runtime");
        runtime.block_on(future)
    }

    fn assert_footer(
        state: &State,
        kind: &str,
        action: &str,
        label: &str,
        can_reveal: bool,
        can_preview: bool,
        can_copy_path: bool,
    ) {
        assert_eq!(state.selected_kind, kind);
        assert_eq!(state.selected_primary_action, action);
        assert_eq!(state.selected_primary_label, label);
        assert_eq!(state.selected_can_reveal, can_reveal);
        assert_eq!(state.selected_can_preview, can_preview);
        assert_eq!(state.selected_can_copy_path, can_copy_path);
    }

    fn footer_snapshot(
        items: Vec<crate::runtime_bridge::SnapshotItem>,
    ) -> crate::runtime_bridge::SearchSnapshot {
        crate::runtime_bridge::SearchSnapshot {
            stale: false,
            query: String::new(),
            trigger_kind: "none".to_string(),
            trigger_label: String::new(),
            trigger_keyword: String::new(),
            trigger_placeholder: ROOT_PLACEHOLDER.to_string(),
            items,
            plugins: Vec::new(),
            status_hint: "results".to_string(),
            select_path: None,
            buffer_count: 0,
        }
    }

    fn secondary_snapshot(
        id: &str,
        label: &str,
        shortcut: &str,
        icon_key: &str,
    ) -> crate::runtime_bridge::SecondaryActionSnapshot {
        let tooltip = if shortcut.is_empty() {
            format!("{label} · ⌥1")
        } else {
            format!("{label} · ⌥1 · {shortcut}")
        };
        crate::runtime_bridge::SecondaryActionSnapshot {
            id: id.to_string(),
            label: label.to_string(),
            shortcut_hint: shortcut.to_string(),
            icon_key: icon_key.to_string(),
            icon_path: String::new(),
            tooltip,
        }
    }

    fn footer_item(
        id: &str,
        kind: &str,
        action: &str,
        path: &str,
        can_reveal: bool,
        can_copy_path: bool,
        autocomplete: &str,
    ) -> crate::runtime_bridge::SnapshotItem {
        crate::runtime_bridge::SnapshotItem {
            id: id.to_string(),
            title: id.to_string(),
            subtitle: String::new(),
            kind: kind.to_string(),
            icon_key: kind.to_string(),
            icon_path: String::new(),
            badge: String::new(),
            path: path.to_string(),
            preview_text: String::new(),
            autocomplete: autocomplete.to_string(),
            primary_action: action.to_string(),
            can_reveal,
            can_copy_path,
            secondary_actions: Vec::new(),
            control_kind: String::new(),
            control_checked: false,
            control_value: String::new(),
            control_options: Vec::new(),
        }
    }

    #[test]
    fn file_icon_categories_follow_fastnet_without_changing_icon_key() {
        assert_eq!(file_icon_category("Notes", true), "folder");
        assert_eq!(file_icon_category("/tmp/report.pdf", false), "pdf");
        assert_eq!(file_icon_category("shot.PNG", false), "image");
        assert_eq!(file_icon_category("clip.mp4", false), "video");
        assert_eq!(file_icon_category("song.flac", false), "audio");
        assert_eq!(file_icon_category("pkg.tar.gz", false), "archive");
        assert_eq!(file_icon_category("spec.docx", false), "document");
        assert_eq!(file_icon_category("sheet.xlsx", false), "spreadsheet");
        assert_eq!(file_icon_category("deck.pptx", false), "presentation");
        assert_eq!(file_icon_category("main.rs", false), "code");
        assert_eq!(file_icon_category("readme.md", false), "text");
        assert_eq!(file_icon_category(".env", false), "file");
        assert_eq!(file_icon_category("Makefile", false), "file");
        assert_eq!(
            icon_category_for_item("file", "file", "/tmp/main.rs", "main.rs"),
            "code"
        );
        assert_eq!(
            icon_category_for_item("app", "app", "/Apps/Safari.app", "Safari"),
            ""
        );
    }

    #[test]
    fn browser_history_trigger_is_its_own_pill() {
        let (kind, label, keyword, placeholder) = preview_trigger("bh notes");
        assert_eq!(kind, "history");
        assert_eq!(label, "History");
        assert_eq!(keyword, "bh");
        assert_eq!(placeholder, "Search browser history");
    }

    #[test]
    fn quicklink_window_menu_and_buffer_triggers_have_their_own_pills() {
        let (kind, label, keyword, _) = preview_trigger("ql crates");
        assert_eq!(kind, "quicklink");
        assert_eq!(label, "Quicklink");
        assert_eq!(keyword, "ql");

        let (kind, label, keyword, _) = preview_trigger("win Safari");
        assert_eq!(kind, "windows");
        assert_eq!(label, "Windows");
        assert_eq!(keyword, "win");

        let (kind, label, keyword, _) = preview_trigger("menu Save");
        assert_eq!(kind, "menu");
        assert_eq!(label, "Menu Bar");
        assert_eq!(keyword, "menu");

        let (kind, label, keyword, _) = preview_trigger("wm left");
        assert_eq!(kind, "window");
        assert_eq!(label, "Window");
        assert_eq!(keyword, "wm");

        let (kind, label, keyword, placeholder) = preview_trigger("buf notes");
        assert_eq!(kind, "buffer");
        assert_eq!(label, "Buffer");
        assert_eq!(keyword, "buf");
        assert!(placeholder.to_ascii_lowercase().contains("buffer"));
    }

    #[test]
    fn clipboard_image_rows_keep_path_ocr_preview_and_actions() {
        let mut item = footer_item(
            "clipboard:7",
            "clipboard",
            "paste_text",
            "/tmp/clipboard-images/abc.png",
            true,
            false,
            "",
        );
        item.icon_key = "clipboard".to_string();
        item.preview_text = "Hello Spark\n12×8".to_string();
        item.badge = "OCR".to_string();
        item.title = "Image · Hello Spark".to_string();
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![item]));
        let row = &state.items[0];
        assert_eq!(row.icon_key, "clipboard");
        assert_eq!(row.path, "/tmp/clipboard-images/abc.png");
        assert!(row.preview_text.contains("Hello Spark"));
        assert_eq!(row.primary_action, "paste_text");
        assert!(row.can_reveal);
        assert_eq!(state.selected_preview, row.preview_text);
        assert_eq!(state.selected_primary_action, "paste_text");
    }

    #[test]
    fn toggle_buffer_selected_adds_files_and_ignores_other_kinds() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        crate::runtime_bridge::clear_file_buffer_for_test();
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![footer_item(
            "calc",
            "calc",
            "copy_text",
            "",
            false,
            false,
            "",
        )]));
        let toast = state.status_toast.clone();
        state.toggle_buffer_selected();
        assert_eq!(state.buffer_count, 0);
        assert_eq!(state.status_toast, toast);

        let root = std::env::temp_dir().join(format!(
            "spark-page-buffer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("notes.txt");
        std::fs::write(&file, b"n").unwrap();
        state.apply_search_snapshot(footer_snapshot(vec![footer_item(
            "file",
            "file",
            "open_path",
            file.to_str().unwrap(),
            true,
            true,
            "",
        )]));
        state.toggle_buffer_selected();
        assert_eq!(state.buffer_count, 1);
        assert_eq!(state.status_toast, "Added to buffer (1 files)");
        state.toggle_buffer_selected();
        assert_eq!(state.buffer_count, 0);
        assert_eq!(state.status_toast, "Removed from buffer (0 files)");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn case_color_and_grep_triggers_have_their_own_pills() {
        let (kind, label, keyword, placeholder) = preview_trigger("case helloWorld");
        assert_eq!(kind, "case");
        assert_eq!(label, "Case");
        assert_eq!(keyword, "case");
        assert!(placeholder.contains("helloWorld"));

        let (kind, label, keyword, placeholder) = preview_trigger("color #006CEC");
        assert_eq!(kind, "color");
        assert_eq!(label, "Color");
        assert_eq!(keyword, "color");
        assert!(placeholder.contains("#hex"));

        let (kind, label, keyword, placeholder) = preview_trigger("RG TODO");
        assert_eq!(kind, "rg");
        assert_eq!(label, "Grep");
        assert_eq!(keyword, "RG");
        assert!(placeholder.to_ascii_lowercase().contains("file"));
    }

    #[test]
    fn color_swatch_keeps_only_palette_hex() {
        assert_eq!(color_swatch("palette", "#006CEC"), "#006CEC");
        assert_eq!(color_swatch("palette", "  #ec4899  "), "#ec4899");
        assert_eq!(color_swatch("palette", "#006CEC80"), "#006CEC80");
        assert_eq!(color_swatch("palette", "#fff"), "#fff");
        assert_eq!(color_swatch("palette", "blue"), "");
        assert_eq!(color_swatch("palette", "#xyzxyz"), "");
        assert_eq!(color_swatch("folder", "#006CEC"), "");

        let mut item = footer_item("hex", "plugin", "copy_text", "", false, false, "");
        item.icon_key = "palette".to_string();
        item.badge = "#006CEC".to_string();
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![item]));
        assert_eq!(state.items[0].swatch, "#006CEC");
    }

    #[test]
    fn path_breadcrumbs_split_directories_and_collapse_the_middle() {
        let crumbs = build_path_breadcrumbs("~/draki-spark/crates/spark-core", false);
        let labels: Vec<_> = crumbs.iter().map(|crumb| crumb.label.as_str()).collect();
        assert_eq!(labels, ["~", "draki-spark", "crates", "spark-core"]);
        assert_eq!(crumbs[0].path, "~/");
        assert_eq!(crumbs[1].path, "~/draki-spark/");
        assert_eq!(crumbs[2].path, "~/draki-spark/crates/");
        assert_eq!(crumbs[3].path, "~/draki-spark/crates/spark-core/");

        let file = build_path_breadcrumbs("~/draki-spark/README.md", true);
        assert_eq!(file[1].path, "~/draki-spark/");
        assert_eq!(file[2].path, "~/draki-spark/README.md");
        assert!(!file[2].path.ends_with('/'));

        let long = build_path_breadcrumbs("~/a/b/c/d/e", false);
        let labels: Vec<_> = long.iter().map(|crumb| crumb.label.as_str()).collect();
        assert_eq!(labels, ["~", "…", "d", "e"]);
        assert!(long[1].path.is_empty());
        assert_eq!(long[2].path, "~/a/b/c/d/");
        assert_eq!(long[3].path, "~/a/b/c/d/e/");

        let absolute = build_path_breadcrumbs("/usr/local/share/man/man1/ls.1", true);
        let labels: Vec<_> = absolute.iter().map(|crumb| crumb.label.as_str()).collect();
        assert_eq!(labels, ["/", "…", "man1", "ls.1"]);
        assert_eq!(absolute[2].path, "/usr/local/share/man/man1/");
        assert_eq!(absolute[3].path, "/usr/local/share/man/man1/ls.1");

        assert_eq!(build_path_breadcrumbs("~/", false)[0].path, "~/");
        assert_eq!(build_path_breadcrumbs("/", false)[0].path, "/");
    }

    #[test]
    fn path_breadcrumbs_follow_selection_and_file_preview() {
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![footer_item(
            "dir",
            "folder",
            "open_path",
            "/tmp/draki-spark/crates/spark-core",
            true,
            true,
            "/tmp/draki-spark/crates/spark-core/",
        )]));
        let labels: Vec<_> = state
            .path_breadcrumbs
            .iter()
            .map(|crumb| crumb.label.as_str())
            .collect();
        assert_eq!(labels, ["/", "…", "crates", "spark-core"]);
        assert!(state.path_breadcrumbs.last().unwrap().path.ends_with('/'));

        state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
            stale: false,
            path: "/tmp/draki-spark/crates/spark-core/lib.rs".to_string(),
            name: "lib.rs".to_string(),
            kind: "code".to_string(),
            language: "rust".to_string(),
            summary: String::new(),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            ..crate::runtime_bridge::PreviewSnapshot::stale()
        });
        let labels: Vec<_> = state
            .path_breadcrumbs
            .iter()
            .map(|crumb| crumb.label.as_str())
            .collect();
        assert_eq!(labels, ["/", "…", "spark-core", "lib.rs"]);
        assert_eq!(
            state.path_breadcrumbs[2].path,
            "/tmp/draki-spark/crates/spark-core/"
        );
        assert_eq!(
            state.path_breadcrumbs[3].path,
            "/tmp/draki-spark/crates/spark-core/lib.rs"
        );
    }

    #[test]
    fn open_breadcrumb_path_selects_a_visible_file() {
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![
            footer_item(
                "dir",
                "folder",
                "open_path",
                "/tmp/docs",
                true,
                true,
                "/tmp/docs/",
            ),
            footer_item(
                "file",
                "file",
                "open_path",
                "/tmp/docs/notes.txt",
                true,
                true,
                "",
            ),
        ]));
        let future = state.open_breadcrumb_path("/tmp/docs/notes.txt".to_string());
        assert_eq!(state.selected_index, 1);
        assert_eq!(state.selected_path, "/tmp/docs/notes.txt");
        assert!(state.preview_open);
        assert_eq!(
            state.path_breadcrumbs.last().unwrap().path,
            "/tmp/docs/notes.txt"
        );
        drop(future);
    }

    #[test]
    fn snippet_editor_refills_appends_and_clears() {
        let mut state = State {
            snippets: vec![SnippetDisplay {
                id: "daily".to_string(),
                name: "Daily Standup".to_string(),
                keywords: vec!["standup".to_string(), "daily".to_string()],
                keywords_text: "standup, daily".to_string(),
                body: "Date: {date}\n- Today:".to_string(),
                body_preview: "Date: {date} - Today:".to_string(),
            }],
            ..State::default()
        };
        state.edit_snippet("missing".to_string());
        assert!(state.status_toast.contains("not found"));
        state.edit_snippet("daily".to_string());
        assert_eq!(state.snippet_id, "daily");
        assert_eq!(state.snippet_name, "Daily Standup");
        assert_eq!(state.snippet_keywords, "standup, daily");
        assert_eq!(state.snippet_body, "Date: {date}\n- Today:");
        state.append_snippet_token("{uuid}".to_string());
        assert!(state.snippet_body.ends_with(" {uuid}"));
        state.clear_snippet_draft();
        assert!(state.snippet_id.is_empty());
        assert!(state.snippet_name.is_empty());
        assert!(state.snippet_keywords.is_empty());
        assert!(state.snippet_body.is_empty());
    }

    #[test]
    fn snippet_save_refreshes_the_list_and_clears_the_draft() {
        let mut state = State {
            snippet_name: "  ".to_string(),
            snippet_body: "body".to_string(),
            ..State::default()
        };
        state.save_snippet();
        assert_eq!(state.status_toast, "Snippet name and body are required");

        state.snippet_id = "daily".to_string();
        state.snippet_name = "Daily Standup".to_string();
        state.snippet_keywords = "standup, daily, standup".to_string();
        state.snippet_body = "Date: {date}\n- Today:".to_string();
        state.finish_snippet_save(vec![crate::runtime_bridge::SnippetCard {
            id: "daily".to_string(),
            name: "Daily Standup".to_string(),
            keywords: parse_snippet_keywords("standup, daily, standup"),
            body: "Date: {date}\n- Today:".to_string(),
        }]);
        assert!(state.snippet_id.is_empty());
        assert!(state.snippet_body.is_empty());
        assert_eq!(state.snippets.len(), 1);
        assert_eq!(state.snippets[0].keywords_text, "standup, daily");
        assert_eq!(state.snippets[0].body_preview, "Date: {date} - Today:");
        assert_eq!(state.status_toast, "Snippet saved");

        state.edit_snippet("daily".to_string());
        state.finish_snippet_delete("daily", Vec::new());
        assert!(state.snippets.is_empty());
        assert!(state.snippet_id.is_empty());
        assert_eq!(state.status_toast, "Snippet deleted");
    }

    #[test]
    fn browser_source_cards_keep_their_enabled_flag() {
        let mapped = map_browser_sources(vec![
            crate::runtime_bridge::BrowserSourceCard {
                id: "chrome".to_string(),
                name: "Chrome".to_string(),
                enabled: true,
            },
            crate::runtime_bridge::BrowserSourceCard {
                id: "edge".to_string(),
                name: "Edge".to_string(),
                enabled: false,
            },
        ]);
        assert!(mapped[0].enabled);
        assert!(!mapped[1].enabled);
        let state = State {
            browser_sources: mapped,
            ..State::default()
        };
        let next = state
            .browser_sources
            .iter()
            .find(|source| source.id == "edge")
            .map(|source| !source.enabled);
        assert_eq!(next, Some(true));
    }

    #[test]
    fn escape_priority_is_cheatsheet_then_settings_then_normal_then_hide() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State {
            show_cheatsheet: true,
            show_settings: true,
            vim_normal: true,
            vim_mode: true,
            ..State::default()
        };
        drop(state.handle_escape());
        assert!(!state.show_cheatsheet);
        assert!(state.show_settings);
        assert!(state.vim_normal);

        drop(state.handle_escape());
        assert!(!state.show_settings);
        assert!(state.vim_normal);

        state.vim_normal = false;
        state.visible_first_index = 4;
        drop(state.handle_escape());
        assert!(state.vim_normal);
        assert_eq!(state.visible_first_index, 4);

        drop(state.handle_escape());
        assert!(!state.vim_normal);
        assert!(!crate::runtime_bridge::launcher_is_visible());

        state.vim_mode = false;
        state.vim_normal = false;
        state.show_onboarding = true;
        drop(state.handle_escape());
        assert!(!state.show_onboarding);
        assert!(!state.vim_normal);
        drop(state.handle_escape());
        assert!(!state.vim_normal);
        assert!(!crate::runtime_bridge::launcher_is_visible());
    }

    #[test]
    fn refresh_summon_returns_to_insert_and_closes_the_cheatsheet() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        crate::runtime_bridge::stage_plain_summon_for_test();
        let mut state = State {
            show_settings: true,
            vim_normal: true,
            show_cheatsheet: true,
            ..State::default()
        };
        let future = state.refresh_summon();
        assert!(!state.vim_normal);
        assert!(!state.show_cheatsheet);
        assert!(state.show_settings);
        drop(future);
    }

    #[test]
    fn visible_digits_jump_relative_to_the_first_visible_row() {
        let mut state = numbered_state(12);
        state.visible_first_index = 2;
        drop(state.jump_visible_digit(1));
        assert_eq!(state.selected_index, 2);
        drop(state.jump_visible_digit(9));
        assert_eq!(state.selected_index, 10);
        drop(state.jump_visible_digit(9));
        assert_eq!(state.selected_index, 10);
        state.visible_first_index = 8;
        drop(state.jump_visible_digit(9));
        assert_eq!(state.selected_index, 10);
        assert_eq!(state.leap_actions.len(), state.selected_actions.len());
    }

    #[test]
    fn leap_letters_follow_the_selected_secondary_slots() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State::default();
        let mut notes = footer_item(
            "notes",
            "file",
            "open_path",
            "/tmp/notes.txt",
            true,
            true,
            "",
        );
        notes.secondary_actions = vec![
            secondary_snapshot("reveal", "Reveal in Finder", "⌘R", "finder"),
            secondary_snapshot("copy-path", "Copy Path", "⇧⌘C", "copy"),
            secondary_snapshot("copy-name", "Copy Name", "", "filename"),
        ];
        let mut other = footer_item("other", "plugin", "execute_plugin", "", false, false, "");
        other.secondary_actions = vec![secondary_snapshot("open", "Open Link", "", "folder")];
        state.apply_search_snapshot(footer_snapshot(vec![notes, other]));
        let slots: Vec<_> = state
            .leap_actions
            .iter()
            .map(|action| {
                (
                    action.letter.as_str(),
                    action.action.as_str(),
                    action.test_id.as_str(),
                    action.label.as_str(),
                )
            })
            .collect();
        assert_eq!(
            slots,
            vec![
                ("A", "secondary", "spark-secondary-1", "Reveal in Finder"),
                ("S", "secondary", "spark-secondary-2", "Copy Path"),
                ("D", "secondary", "spark-secondary-3", "Copy Name"),
            ]
        );
        assert_eq!(state.selected_actions.len(), state.leap_actions.len());
        assert_eq!(state.selected_actions[0].letter, "A");
        assert_eq!(
            state.selected_actions[0].tooltip,
            "Reveal in Finder · ⌥1 · ⌘R"
        );
        state.selected_index = 1;
        state.sync_selection();
        assert_eq!(state.leap_actions.len(), 1);
        assert_eq!(state.leap_actions[0].letter, "A");
        assert_eq!(state.leap_actions[0].label, "Open Link");
        let future = state.activate_leap_action(0);
        drop(future);
    }

    #[test]
    fn vim_space_toggles_preview_unless_the_row_has_a_control() {
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(vec![footer_item(
            "notes",
            "file",
            "open_path",
            "/tmp/notes.txt",
            true,
            true,
            "",
        )]));
        let preview = state.vim_space();
        assert!(state.preview_open);
        drop(preview);

        let mut toggled = footer_item("dark", "setting", "execute_plugin", "", false, false, "");
        toggled.control_kind = "toggle".to_string();
        toggled.control_checked = true;
        state.apply_search_snapshot(footer_snapshot(vec![toggled]));
        assert_eq!(state.selected_control_kind, "toggle");
        let action = state.vim_space();
        assert_eq!(state.status_toast, "Working…");
        assert!(!state.preview_open);
        drop(action);

        let mut choices = footer_item(
            "appearance",
            "setting",
            "execute_plugin",
            "",
            false,
            false,
            "",
        );
        choices.control_kind = "choices".to_string();
        choices.control_value = "light".to_string();
        choices.control_options = vec![
            crate::runtime_bridge::ControlChoiceSnapshot {
                value: "light".to_string(),
                label: "Light".to_string(),
            },
            crate::runtime_bridge::ControlChoiceSnapshot {
                value: "dark".to_string(),
                label: "Dark".to_string(),
            },
        ];
        state.apply_search_snapshot(footer_snapshot(vec![choices]));
        assert_eq!(
            next_control_value(&state.items[0].control_options, "light"),
            "dark"
        );
        assert_eq!(
            next_control_value(&state.items[0].control_options, "dark"),
            "light"
        );
    }

    #[test]
    fn vim_navigation_and_jump_list_walk_backward_and_forward() {
        let mut state = numbered_state(6);
        drop(state.jump_visible_digit(1));
        assert_eq!(state.selected_index, 0);
        state.visible_first_index = 0;
        drop(state.jump_visible_digit(4));
        assert_eq!(state.selected_index, 3);
        drop(state.jump_first());
        assert_eq!(state.selected_index, 0);
        drop(state.jump_last());
        assert_eq!(state.selected_index, 5);
        drop(state.jump_back());
        assert_eq!(state.selected_index, 0);
        drop(state.jump_back());
        assert_eq!(state.selected_index, 3);
        drop(state.jump_forward());
        assert_eq!(state.selected_index, 0);
        drop(state.jump_forward());
        assert_eq!(state.selected_index, 5);
        drop(state.move_down());
        assert_eq!(state.selected_index, 5);
        state.selected_index = 2;
        state.sync_selection();
        drop(state.move_down());
        assert_eq!(state.selected_index, 3);
        drop(state.move_up());
        assert_eq!(state.selected_index, 2);
    }

    #[test]
    fn directory_drill_is_a_jump_list_entry() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State {
            query: "/tmp/".to_string(),
            trigger_kind: "files".to_string(),
            ..State::default()
        };
        state.apply_search_snapshot({
            let mut snapshot = footer_snapshot(vec![footer_item(
                "docs",
                "folder",
                "open_path",
                "/tmp/docs",
                true,
                true,
                "/tmp/docs/",
            )]);
            snapshot.query = "/tmp/".to_string();
            snapshot.trigger_kind = "files".to_string();
            snapshot.trigger_keyword = "/".to_string();
            snapshot
        });
        let future = state.drill_into_selected();
        assert_eq!(state.query, "/tmp/docs/");
        drop(future);
        let back = state.jump_back();
        assert_eq!(state.query, "/tmp/");
        drop(back);
        let forward = state.jump_forward();
        assert_eq!(state.query, "/tmp/docs/");
        drop(forward);
    }

    #[test]
    fn yank_uses_the_selected_item_not_the_open_preview_path() {
        let mut state = State::default();
        let mut web = footer_item("web", "web", "open_url", "", false, false, "");
        web.title = "Search".to_string();
        web.subtitle = "https://example.com/rust".to_string();
        let mut calc = footer_item("calc", "calc", "copy_text", "", false, false, "4");
        calc.title = "4".to_string();
        calc.subtitle = "2+2 = 4".to_string();
        let mut clip = footer_item(
            "clip",
            "clipboard",
            "paste_text",
            "/tmp/image.png",
            false,
            false,
            "",
        );
        clip.title = "Image".to_string();
        clip.preview_text = "Hello Spark".to_string();
        let mut snippet = footer_item("sig", "plugin", "paste_text", "", false, false, "");
        snippet.badge = "Snippet".to_string();
        snippet.icon_key = "snippet".to_string();
        snippet.preview_text = "snippet body".to_string();
        snippet.title = "Sig".to_string();
        state.apply_search_snapshot(footer_snapshot(vec![
            footer_item(
                "notes",
                "file",
                "open_path",
                "/tmp/notes.txt",
                true,
                true,
                "",
            ),
            web,
            calc,
            clip,
            snippet,
        ]));
        state.preview_open = true;
        state.preview_path = "/tmp/OTHER-PREVIEW".to_string();
        let file = state.selected_yank().unwrap();
        assert_eq!(file.text, "/tmp/notes.txt");
        assert_eq!(file.toast, "Copied path");
        state.selected_index = 1;
        state.sync_selection();
        let web = state.selected_yank().unwrap();
        assert_eq!(web.text, "https://example.com/rust");
        assert_eq!(web.toast, "Copied URL");
        state.selected_index = 2;
        state.sync_selection();
        let calc = state.selected_yank().unwrap();
        assert_eq!(calc.text, "4");
        assert_eq!(calc.toast, "Copied result");
        state.selected_index = 3;
        state.sync_selection();
        let clip = state.selected_yank().unwrap();
        assert_eq!(clip.text, "Hello Spark");
        assert_eq!(clip.toast, "Copied text");
        state.selected_index = 4;
        state.sync_selection();
        let snippet = state.selected_yank().unwrap();
        assert_eq!(snippet.text, "snippet body");
        assert_eq!(snippet.toast, "Copied text");
    }

    #[test]
    fn paging_reanchors_leap_badges_when_geometry_is_absent() {
        let mut state = numbered_state(20);
        drop(state.page_down());
        assert_eq!(state.selected_index, FULL_PAGE_ROWS);
        assert_eq!(state.visible_first_index, FULL_PAGE_ROWS);
        drop(state.half_page_down());
        assert_eq!(state.selected_index, FULL_PAGE_ROWS + HALF_PAGE_ROWS);
        assert_eq!(state.visible_first_index, state.selected_index);
        drop(state.page_up());
        assert_eq!(state.selected_index, HALF_PAGE_ROWS);
        drop(state.page_up());
        assert_eq!(state.selected_index, 0);
        assert_eq!(state.visible_first_index, 0);
        drop(state.jump_last());
        drop(state.half_page_up());
        assert_eq!(state.selected_index, 19 - HALF_PAGE_ROWS);
    }

    #[test]
    fn disabling_vim_mode_makes_escape_hide_instead_of_entering_normal() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State {
            vim_mode: true,
            ..State::default()
        };
        state.toggle_vim_mode();
        assert!(!state.vim_mode);
        assert!(!crate::runtime_bridge::load_vim_mode());
        state.vim_normal = true;
        state.show_cheatsheet = true;
        state.toggle_vim_mode();
        assert!(state.vim_mode);
        assert!(!state.vim_normal);
        assert!(!state.show_cheatsheet);
        state.toggle_vim_mode();
        assert!(!state.vim_mode);
        drop(state.handle_escape());
        assert!(!state.vim_normal);
        assert!(!crate::runtime_bridge::launcher_is_visible());
        state.toggle_vim_mode();
    }

    #[test]
    fn rich_preview_fields_follow_the_snapshot_and_pages_clamp() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State {
            preview_open: true,
            ..State::default()
        };
        state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
            stale: false,
            path: "/tmp/deck.pdf".to_string(),
            name: "deck.pdf".to_string(),
            kind: "pdf".to_string(),
            language: String::new(),
            summary: "12 pages".to_string(),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            image_path: "/tmp/spark/previews/deck-1.png".to_string(),
            width: 1920,
            height: 1080,
            page: 1,
            page_count: 3,
            duration_ms: 16_000,
        });
        assert_eq!(state.preview_image_path, "/tmp/spark/previews/deck-1.png");
        assert_eq!(state.preview_width, 1920);
        assert_eq!(state.preview_height, 1080);
        assert_eq!(state.preview_page, 1);
        assert_eq!(state.preview_page_count, 3);
        assert_eq!(state.preview_duration_ms, 16_000);
        assert_eq!(state.preview_duration_label, "0:16");

        drop(state.prev_preview_page());
        assert_eq!(state.preview_page, 1);
        drop(state.next_preview_page());
        assert_eq!(state.preview_page, 2);
        drop(state.next_preview_page());
        assert_eq!(state.preview_page, 3);
        drop(state.next_preview_page());
        assert_eq!(state.preview_page, 3);
        drop(state.prev_preview_page());
        assert_eq!(state.preview_page, 2);
    }

    #[test]
    fn clipboard_png_preview_keeps_the_image_and_ocr_text() {
        let root = std::env::temp_dir().join(format!(
            "spark-clip-preview-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let png = root.join("shot.png");
        std::fs::write(&png, b"png").unwrap();
        let path = png.to_string_lossy().into_owned();
        let mut state = State {
            selected_kind: "clipboard".to_string(),
            selected_path: path.clone(),
            selected_preview: "Hello Spark".to_string(),
            preview_open: true,
            ..State::default()
        };
        state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
            stale: false,
            path: path.clone(),
            name: "shot.png".to_string(),
            kind: "image".to_string(),
            language: String::new(),
            summary: String::new(),
            markdown: String::new(),
            entries: Vec::new(),
            truncated: false,
            image_path: path.clone(),
            width: 12,
            height: 8,
            page: 0,
            page_count: 0,
            duration_ms: 0,
        });
        assert_eq!(state.preview_image_path, path);
        assert_eq!(state.preview_kind, "image");
        assert_eq!(state.preview_markdown, "Hello Spark");
        assert!(state.can_quick_look);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn quick_look_selected_ignores_non_files_and_emits_real_files() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let _ = crate::runtime_bridge::take_quick_look_log();
        let mut state = State {
            selected_kind: "calc".to_string(),
            ..State::default()
        };
        state.quick_look_selected();
        assert!(crate::runtime_bridge::take_quick_look_log().is_empty());

        let root = std::env::temp_dir().join(format!(
            "spark-ql-page-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        state.selected_kind = "folder".to_string();
        state.selected_path = root.to_string_lossy().into_owned();
        state.quick_look_selected();
        assert!(crate::runtime_bridge::take_quick_look_log().is_empty());

        let file = root.join("notes.txt");
        std::fs::write(&file, b"hi").unwrap();
        state.selected_kind = "file".to_string();
        state.selected_path = file.to_string_lossy().into_owned();
        state.quick_look_selected();
        let logged = crate::runtime_bridge::take_quick_look_log();
        assert_eq!(logged.len(), 1);
        assert!(logged[0].ends_with("notes.txt"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normal_mode_ignores_query_edits_until_insert() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let mut state = State {
            query: "hello".to_string(),
            query_input: "hello".to_string(),
            vim_normal: true,
            ..State::default()
        };
        drop(state.set_query("mutated".to_string()));
        drop(state.set_query_input("typed".to_string()));
        assert_eq!(state.query, "hello");
        assert_eq!(state.query_input, "hello");
        state.enter_insert();
        assert!(!state.vim_normal);
        drop(state.set_query("world".to_string()));
        assert_eq!(state.query, "world");
        assert!(!state.vim_normal);
    }

    #[test]
    fn hash_zip_and_top_triggers_have_their_own_pills() {
        let (kind, label, keyword, placeholder) = preview_trigger("hash notes");
        assert_eq!(kind, "hash");
        assert_eq!(label, "Hash");
        assert_eq!(keyword, "hash");
        assert!(placeholder.to_ascii_lowercase().contains("base64"));

        let (kind, label, keyword, _) = preview_trigger("b64 hello");
        assert_eq!(kind, "hash");
        assert_eq!(label, "Hash");
        assert_eq!(keyword, "b64");

        let (kind, label, keyword, _) = preview_trigger("zip folder");
        assert_eq!(kind, "archive");
        assert_eq!(label, "Archive");
        assert_eq!(keyword, "zip");

        let (kind, label, keyword, placeholder) = preview_trigger("top cpu");
        assert_eq!(kind, "top");
        assert_eq!(label, "Processes");
        assert_eq!(keyword, "top");
        assert!(placeholder.to_ascii_lowercase().contains("process"));
    }

    #[test]
    fn builtin_provider_triggers_have_their_own_pills() {
        for (query, kind, label) in [
            ("port 3000", "port", "Ports"),
            ("tab docs", "tabs", "Tabs"),
            ("qr", "qr", "QR Code"),
            ("dk ps", "docker", "Docker"),
            ("k8s pods", "k8s", "Kubernetes"),
            ("ssh web", "ssh", "SSH"),
            ("crate tokio", "crates", "Crates"),
            ("npm react", "npm", "npm"),
            ("clip", "clip", "Clipper"),
            ("otp github", "otp", "2FA / Secrets"),
            ("jwt eyJ", "jwt", "JWT / Cert"),
            ("img scan", "image", "Image & Scan"),
            ("pdf merge", "pdf", "PDF"),
            ("ocr screen", "ocr", "OCR & QR"),
        ] {
            let (resolved, resolved_label, keyword, placeholder) = preview_trigger(query);
            assert_eq!(resolved, kind, "{query}");
            assert_eq!(resolved_label, label, "{query}");
            assert_eq!(keyword, query.split_whitespace().next().unwrap());
            assert!(!placeholder.is_empty(), "{query}");
        }
    }

    #[test]
    fn snippet_fill_populates_preview_escape_and_submit() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        crate::runtime_bridge::show_launcher();
        let mut state = State::default();
        let body = "Hello ${1:Name} / ${2:Topic}";
        state.apply_action_feedback(snippet_fill_feedback(body));
        assert!(state.show_snippet_fill);
        assert_eq!(state.snippet_fill_name, "Greeting");
        assert_eq!(state.snippet_fill_count, 2);
        assert_eq!(state.snip_label_0, "Name");
        assert_eq!(state.snip_value_0, "Name");
        assert_eq!(state.snip_label_1, "Topic");
        assert_eq!(state.snip_value_1, "Topic");
        assert_eq!(state.snippet_fill_preview, "Hello Name / Topic");

        state.set_snip_0("Ada".to_string());
        assert_eq!(state.snippet_fill_preview, "Hello Ada / Topic");
        state.set_snip_1("Rust".to_string());
        assert_eq!(state.snippet_fill_preview, "Hello Ada / Rust");

        state.show_cheatsheet = true;
        drop(state.handle_escape());
        assert!(!state.show_snippet_fill);
        assert!(state.show_cheatsheet);
        assert!(crate::runtime_bridge::launcher_is_visible());
        assert!(state.snippet_fill_preview.is_empty());

        state.apply_action_feedback(snippet_fill_feedback(body));
        state.set_snip_0("Ada".to_string());
        state.set_snip_1("Rust".to_string());
        assert_eq!(state.snippet_fill_preview, "Hello Ada / Rust");
        state.submit_snippet_fill();
        assert!(!state.show_snippet_fill);
        assert_eq!(state.status_toast, "Copied snippet: Greeting");
        assert!(!crate::runtime_bridge::launcher_is_visible());
    }

    fn snippet_fill_feedback(body: &str) -> crate::runtime_bridge::ActionFeedback {
        let fields = spark_plugins_builtin::parse_snippet_placeholders(body)
            .into_iter()
            .map(|field| crate::runtime_bridge::SnippetFillField {
                index: field.index,
                label: field.label,
                value: field.default_value,
            })
            .collect();
        crate::runtime_bridge::ActionFeedback {
            toast: String::new(),
            refresh: false,
            search: crate::runtime_bridge::SearchSnapshot::stale(),
            snippet_fill_id: "greeting".to_string(),
            snippet_fill_name: "Greeting".to_string(),
            snippet_fill_body: body.to_string(),
            snippet_fill_clipboard: String::new(),
            snippet_fill_fields: fields,
        }
    }

    fn numbered_state(count: usize) -> State {
        let items = (0..count)
            .map(|index| {
                footer_item(
                    &format!("item-{index}"),
                    "plugin",
                    "execute_plugin",
                    "",
                    false,
                    false,
                    "",
                )
            })
            .collect();
        let mut state = State::default();
        state.apply_search_snapshot(footer_snapshot(items));
        state
    }
}
