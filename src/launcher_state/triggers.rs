#[allow(unused_imports)]
use super::super::{
    ControlChoiceDisplay, DisplayItem, PathBreadcrumbDisplay, PreviewDirEntryDisplay,
    SecondaryActionDisplay, State,
};
#[allow(unused_imports)]
use super::types::*;

pub(crate) fn strip_keyword(query: &str, keyword: &str) -> String {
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

pub(crate) fn parent_browse_query(query: &str) -> Option<String> {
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

pub(crate) fn is_png_path(path: &str) -> bool {
    std::path::Path::new(path.trim())
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
}

pub(crate) fn clipboard_image_on_disk(kind: &str, path: &str) -> bool {
    kind == "clipboard" && is_png_path(path) && std::path::Path::new(path.trim()).is_file()
}

pub(crate) fn format_preview_duration(duration_ms: u64) -> String {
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
pub(crate) fn preview_trigger(query: &str) -> (&str, &str, &str, &str) {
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
pub(crate) fn collapsed_argument(raw: &str, kind: &str, keyword: &str) -> Option<String> {
    if kind == "none" || keyword.is_empty() || keyword == "/" || keyword == "~" {
        return None;
    }
    let (head, rest) = raw.trim_start().split_once(char::is_whitespace)?;
    if !head.eq_ignore_ascii_case(keyword) {
        return None;
    }
    Some(rest.trim_start().to_string())
}

pub(crate) fn join_keyword(keyword: &str, visible: &str) -> String {
    if visible.is_empty() {
        format!("{keyword} ")
    } else {
        format!("{keyword} {visible}")
    }
}

pub(crate) fn is_path_trigger(kind: &str, keyword: &str) -> bool {
    kind == "files" && (keyword.is_empty() || keyword == "/" || keyword == "~")
}

pub(crate) fn query_chrome(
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
