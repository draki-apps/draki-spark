//! Deterministic virtual filesystem for the browser GPUI WASM preview.

#[derive(Clone, Debug)]
pub struct VirtualEntry {
    pub path: String,
    pub parent: String,
    pub name: String,
    pub is_dir: bool,
    pub size_label: String,
    pub kind_label: String,
    pub icon_key: String,
    pub preview_title: String,
    pub preview_subtitle: String,
    pub preview_body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreadcrumbPart {
    pub label: String,
    pub target_query: String,
}

pub fn initial_entries() -> Vec<VirtualEntry> {
    vec![
        dir(
            "~",
            "",
            "~",
            "4 items",
            "Home Directory",
            "Home Workspace\n\nFolders:\n  projects/   — Active Rust & TypeScript repositories\n  docs/       — Architecture notes & release checklists\n  Downloads/  — Recent 3-OS installers and blockmaps\n  Desktop/    — Scanned receipts and TLS certificates",
        ),
        dir(
            "~/projects",
            "~",
            "projects",
            "2 items",
            "Directory",
            "Projects Workspace\n\n  spark/      — Draki GPUI Spotlight-class launcher\n  notes.md    — Release benchmarks & architecture notes",
        ),
        dir(
            "~/projects/spark",
            "~/projects",
            "spark",
            "6 items",
            "Rust Workspace",
            "draki-spark (v0.3.1)\n\n  Cargo.toml           6.5 KB   Rust workspace manifest\n  README.md            8.8 KB   3-OS overview & triggers\n  draki.json           893 B    Draki v0.3.0 GPUI config\n  app/                 dir      TSX UI & /settings/help\n  plugins/             dir      37 wasm32-wasip2 plugins\n  release-v0.3.1.zip   28.6 MB  Release archive preview",
        ),
        file(
            "~/projects/spark/Cargo.toml",
            "~/projects/spark",
            "Cargo.toml",
            "6.5 KB",
            "TOML · Manifest",
            "file-code",
            "[workspace]\nresolver = \"2\"\nmembers = [\n  \".\",\n  \"crates/spark-core\",\n  \"crates/spark-preview\",\n  \"crates/spark-plugin-host\",\n  \"crates/spark-web-preview\",\n]\n\n[workspace.package]\nversion = \"0.3.1\"\nedition = \"2024\"\nlicense = \"GPL-2.0-only\"\n\n[dependencies]\ngpui = \"=0.3.0\"\ndraki-gpui-core = { version = \"0.3.0\", features = [\"motion\"] }\ndraki-runtime = \"0.3.0\"\ndraki-plugin-autostart = \"0.3.0\"\ndraki-plugin-updater = \"0.3.0\"\nnucleo-matcher = \"0.3\"\nnumbat = \"1.24\"\ncrown = \"0.36.1\"",
        ),
        file(
            "~/projects/spark/README.md",
            "~/projects/spark",
            "README.md",
            "8.8 KB",
            "Markdown",
            "file-text",
            "# Spark\n\nFast, minimalist Spotlight-class desktop launcher for macOS, Windows, and Linux (GNOME Wayland & X11) built with Draki v0.3.0 and native GPUI 0.3.\n\n## Highlights\n- Pure Rust GPUI binary (zero Electron / JS runtime)\n- 37 toggleable sandboxed wasm32-wasip2 plugins + Marks ('a-'z) & File Buffer (buf)\n- 3-OS context summon (Finder / Explorer / GNOME Files, CDP & mozLz40 browsers, Terminals)\n- Vim / Leap mode (Esc -> 1-9 jump, A-G footer actions)\n- Keychain / Win32 Credential Manager / GNOME Keyring + WebDAV sync\n- Launch at Login (--hidden) & updater-plus cached-baseline differential updates",
        ),
        file(
            "~/projects/spark/draki.json",
            "~/projects/spark",
            "draki.json",
            "893 B",
            "JSON · Config",
            "file-code",
            "{\n  \"engine\": \"gpui\",\n  \"appDir\": \"./app\",\n  \"outDir\": \"./src/generated\",\n  \"defaultTheme\": \"system\",\n  \"plugins\": [\"mdx\"],\n  \"window\": {\n    \"title\": \"Spark\",\n    \"width\": 780,\n    \"height\": 540,\n    \"blurredBackground\": true,\n    \"accessory\": true\n  }\n}",
        ),
        dir(
            "~/projects/spark/app",
            "~/projects/spark",
            "app",
            "4 items",
            "Directory",
            "UI Layer (Compiled ahead of time to native GPUI via Draki v0.3.0)\n\n  page.tsx                 Launcher window & split preview\n  settings/page.tsx        Borderless CSD Settings window\n  settings/help/page.tsx   Unified /settings/help MDX guides\n  i18n.ts                  Bilingual EN / zh-CN catalog",
        ),
        file(
            "~/projects/spark/app/page.tsx",
            "~/projects/spark/app",
            "page.tsx",
            "14.8 KB",
            "TypeScript JSX",
            "file-code",
            "import { Column, Row, ScrollArea, Text } from '@draki/core';\nimport { GpuiGlass } from '@draki/gpui-core';\nimport { Motion, springs } from '@draki/motion';\n\nexport default function LauncherPage() {\n  return (\n    <GpuiGlass class=\"w-full h-full rounded-[22px]\">\n      <Motion transition={springs.snappy}>\n        <TriggerPill />\n      </Motion>\n      <SplitPreviewPane />\n    </GpuiGlass>\n  );\n}",
        ),
        file(
            "~/projects/spark/app/settings/help/page.tsx",
            "~/projects/spark/app",
            "settings-help.tsx",
            "4.3 KB",
            "TypeScript JSX · /settings/help",
            "file-code",
            "// Unified /settings/help route rendering all 45 compiled offline MDX guides\nimport { ALL_HELP_DOCS } from '../../../ui/help/registry';\nimport { HelpDocGroup } from '../../../ui/settings/help-doc-view';\n\nexport default function SettingsHelpPage() {\n  return <HelpDocGroup docs={ALL_HELP_DOCS} />;\n}",
        ),
        file(
            "~/projects/spark/release-v0.3.1.zip",
            "~/projects/spark",
            "release-v0.3.1.zip",
            "28.6 MB",
            "ZIP Archive · 6 entries (Safe)",
            "archive",
            "Archive Central Directory (ZIP-Bomb Guard: OK)\nDeclared uncompressed: 72.8 MB · Ratio 2.5:1\n\n  [dir]  Spark.app/\n  [file] Spark.app/Contents/MacOS/spark        26.8 MB\n  [file] Spark.app/Contents/Info.plist          1.4 KB\n  [dir]  plugins/ (37 wasm32-wasip2 modules)\n  [file] plugins/spark-plugin-github.wasm      64.2 KB\n  [file] plugins/spark-plugin-tmux.wasm        52.4 KB\n  [file] update-manifest-macos-aarch64.json     1.2 KB",
        ),
        file(
            "~/projects/notes.md",
            "~/projects",
            "notes.md",
            "1.8 KB",
            "Markdown",
            "file-text",
            "# Release v0.3.1 Benchmarks\n\n- Cold startup to first frame: ~38 ms (native GPUI 0.3)\n- Fuzzy + Pinyin search across 4,000 items: < 1.2 ms\n- Idle RSS memory: ~34 MB (pure Rust binary, zero Chromium)\n- Differential update blockmap savings: 79-84% smaller downloads",
        ),
        dir(
            "~/docs",
            "~",
            "docs",
            "2 items",
            "Directory",
            "Documentation Folder\n\n  shortcuts.md    Vim / Leap, Marks ('a-'z) & Alt+1..5 reference\n  security.md     WASM sandbox, 3-OS secret stores & SSRF guards",
        ),
        file(
            "~/docs/shortcuts.md",
            "~/docs",
            "shortcuts.md",
            "2.2 KB",
            "Markdown",
            "file-text",
            "# Keyboard Shortcuts\n\n- Up / Down         Move selection + live split preview\n- Enter             Run primary action or enter plugin\n- Tab / Right       Cycle directory tools or preview item\n- Esc               Insert -> Vim Normal -> Hide\n- 1..9 (Normal)     Leap directly to visible row\n- m / ' + a..z      Pin or jump to Global Single-Letter Marks\n- A S D F G         Trigger footer action slots 1..5\n- Cmd+, / Ctrl+,    Open Settings (including Help MDX guides)",
        ),
        file(
            "~/docs/security.md",
            "~/docs",
            "security.md",
            "2.5 KB",
            "Markdown",
            "file-text",
            "# Security Model\n\n- WASM Plugins: 37 wasm32-wasip2 modules under Wasmtime epoch + 64 MiB cap\n- TOTP Vault: Argon2id + AES-256-GCM via Keychain, Win32 Credential Mgr, or GNOME Keyring\n- ZIP Guard: Inspects central directory before inflating (blocks bombs & Zip-Slip)\n- Updater: SHA-256 + Ed25519 verified baseline cache & codesign parity check",
        ),
        dir(
            "~/Downloads",
            "~",
            "Downloads",
            "3 items",
            "Directory",
            "Downloads (v0.3.1 · 3-OS Parity)\n\n  spark-macos-aarch64.dmg          28.6 MB  macOS Disk Image\n  spark-windows-x86_64-setup.exe   26.1 MB  Windows NSIS Installer\n  spark-linux-x86_64.deb           45.7 MB  Debian / Ubuntu Package",
        ),
        file(
            "~/Downloads/spark-macos-aarch64.dmg",
            "~/Downloads",
            "spark-macos-aarch64.dmg",
            "28.6 MB",
            "macOS Disk Image",
            "package",
            "Spark v0.3.1 · macOS Apple Silicon (aarch64)\n\nFile: spark-macos-aarch64.dmg\nDelta Bundle: spark-macos-aarch64.app.tar.gz + .blockmap (14.5 KB)\nUpdater: Verified baseline cache + atomic Spark.app swap",
        ),
        file(
            "~/Downloads/spark-windows-x86_64-setup.exe",
            "~/Downloads",
            "spark-windows-x86_64-setup.exe",
            "26.1 MB",
            "Windows NSIS Installer",
            "package",
            "Spark v0.3.1 · Windows 10 / 11 (x86_64)\n\nFile: spark-windows-x86_64-setup.exe\nIncludes: Win32 Credential Manager, Shell thumbnails, WinRT OCR, DWM tiling & updater-plus .blockmap",
        ),
        file(
            "~/Downloads/spark-linux-x86_64.deb",
            "~/Downloads",
            "spark-linux-x86_64.deb",
            "45.7 MB",
            "Debian Package",
            "package",
            "Spark v0.3.1 · Linux x86_64 (GNOME Wayland & X11)\n\nInstall:\n  sudo apt install ./spark-linux-x86_64.deb\n\nAlso available as spark-linux-x86_64.rpm and spark-linux-x86_64.AppImage on GitHub Releases.",
        ),
        dir(
            "~/Desktop",
            "~",
            "Desktop",
            "1 item",
            "Directory",
            "Desktop\n\n  server-cert.pem   1.9 KB   TLS Certificate (X.509)",
        ),
        file(
            "~/Desktop/server-cert.pem",
            "~/Desktop",
            "server-cert.pem",
            "1.9 KB",
            "X.509 Certificate (PEM)",
            "certificate",
            "X.509 Certificate Summary\n\nSubject:  CN=spark.draki.dev\nIssuer:   CN=Let's Encrypt E6, O=Let's Encrypt\nSANs:     DNS:spark.draki.dev, DNS:*.draki.dev\nKey:      ECDSA P-256 (256-bit)\nValidity: Valid (84 days remaining)\nSHA-256:  9f:4a:2c:81:d0:11:e7:3b:6c:04:fa:92:18:5e:aa:7c",
        ),
    ]
}

fn dir(
    path: &str,
    parent: &str,
    name: &str,
    size_label: &str,
    kind_label: &str,
    preview_body: &str,
) -> VirtualEntry {
    VirtualEntry {
        path: path.to_string(),
        parent: parent.to_string(),
        name: name.to_string(),
        is_dir: true,
        size_label: size_label.to_string(),
        kind_label: kind_label.to_string(),
        icon_key: "folder".to_string(),
        preview_title: name.to_string(),
        preview_subtitle: format!("{kind_label} · {size_label}"),
        preview_body: preview_body.to_string(),
    }
}

fn file(
    path: &str,
    parent: &str,
    name: &str,
    size_label: &str,
    kind_label: &str,
    icon_key: &str,
    preview_body: &str,
) -> VirtualEntry {
    VirtualEntry {
        path: path.to_string(),
        parent: parent.to_string(),
        name: name.to_string(),
        is_dir: false,
        size_label: size_label.to_string(),
        kind_label: kind_label.to_string(),
        icon_key: icon_key.to_string(),
        preview_title: name.to_string(),
        preview_subtitle: format!("{kind_label} · {size_label}"),
        preview_body: preview_body.to_string(),
    }
}

pub fn normalize_browse_query(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed == "/" {
        return ("~".to_string(), String::new());
    }
    let normalized = if let Some(rest) = trimmed.strip_prefix("~/") {
        format!("~/{}", rest.trim_start_matches('/'))
    } else if trimmed == "~" {
        "~".to_string()
    } else if let Some(rest) = trimmed.strip_prefix('/') {
        let rest = rest.trim_start_matches('/');
        if rest.is_empty() {
            "~".to_string()
        } else {
            format!("~/{rest}")
        }
    } else {
        return ("~".to_string(), trimmed.to_string());
    };

    if let Some(dir_path) = normalized.strip_suffix('/') {
        let clean = if dir_path.is_empty() { "~" } else { dir_path };
        return (clean.to_string(), String::new());
    }
    if normalized == "~" {
        return ("~".to_string(), String::new());
    }
    if let Some((parent, leaf)) = normalized.rsplit_once('/') {
        let parent = if parent.is_empty() { "~" } else { parent };
        return (parent.to_string(), leaf.to_string());
    }
    ("~".to_string(), normalized)
}

pub fn breadcrumbs_for(path: &str) -> Vec<BreadcrumbPart> {
    let clean = path.trim_end_matches('/');
    if clean.is_empty() || clean == "~" {
        return vec![BreadcrumbPart {
            label: "~".to_string(),
            target_query: "~/".to_string(),
        }];
    }
    let mut parts = vec![BreadcrumbPart {
        label: "~".to_string(),
        target_query: "~/".to_string(),
    }];
    let rest = clean.strip_prefix("~/").unwrap_or(clean);
    let mut accum = "~".to_string();
    for seg in rest.split('/').filter(|s| !s.is_empty()) {
        accum.push('/');
        accum.push_str(seg);
        parts.push(BreadcrumbPart {
            label: seg.to_string(),
            target_query: format!("{accum}/"),
        });
    }
    parts
}
