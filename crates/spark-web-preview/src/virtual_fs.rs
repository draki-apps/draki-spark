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
            "Home Workspace\n\nFolders:\n  projects/   — Active Rust & TypeScript repositories\n  docs/       — Architecture notes & release checklists\n  Downloads/  — Recent installers and archives\n  Desktop/    — Scanned receipts and screenshots",
        ),
        dir(
            "~/projects",
            "~",
            "projects",
            "2 items",
            "Directory",
            "Projects Workspace\n\n  spark/      — Draki GPUI Spotlight-class launcher\n  notes.md    — Quick scratchpad & benchmarks",
        ),
        dir(
            "~/projects/spark",
            "~/projects",
            "spark",
            "6 items",
            "Rust Workspace",
            "draki-spark (v0.1.1)\n\n  Cargo.toml           4.1 KB   Rust workspace manifest\n  README.md            6.2 KB   Project overview\n  draki.json           710 B    GPUI window & bundle config\n  app/                 dir      TSX UI & i18n catalog\n  crates/              dir      Core, host & 32 plugins\n  release-v0.1.1.zip   28.4 MB  Release archive preview",
        ),
        file(
            "~/projects/spark/Cargo.toml",
            "~/projects/spark",
            "Cargo.toml",
            "4.1 KB",
            "TOML · Manifest",
            "file-code",
            "[workspace]\nresolver = \"2\"\nmembers = [\n  \".\",\n  \"crates/spark-core\",\n  \"crates/spark-plugin-host\",\n  \"crates/spark-plugins-builtin\",\n  \"crates/spark-web-preview\",\n]\n\n[workspace.package]\nversion = \"0.1.1\"\nedition = \"2024\"\nlicense = \"GPL-2.0-only\"\n\n[dependencies]\ngpui = \"=0.3.0\"\ndrake-runtime = { branch = \"main\" }\nnucleo-matcher = \"0.3\"\nnumbat = \"1.24\"\ncrown = \"0.36.1\"",
        ),
        file(
            "~/projects/spark/README.md",
            "~/projects/spark",
            "README.md",
            "6.2 KB",
            "Markdown",
            "file-text",
            "# Spark\n\nFast, minimalist Spotlight-class desktop launcher built with Draki and native GPUI.\n\n## Highlights\n- Pure Rust GPUI binary (zero Electron / JS runtime)\n- 32 built-in plugins + 5 sandboxed wasm32-wasip2 plugins\n- Context-aware summon (Finder, Browser, Terminal, Editors)\n- Vim / Leap mode (Esc -> 1-9 jump, A-G footer actions)\n- Encrypted WebDAV config & TOTP vault sync\n- Differential updates via updater-plus blockmaps",
        ),
        file(
            "~/projects/spark/draki.json",
            "~/projects/spark",
            "draki.json",
            "710 B",
            "JSON · Config",
            "file-code",
            "{\n  \"engine\": \"gpui\",\n  \"appDir\": \"./app\",\n  \"outDir\": \"./src/generated\",\n  \"defaultTheme\": \"system\",\n  \"window\": {\n    \"title\": \"Spark\",\n    \"width\": 780,\n    \"height\": 540,\n    \"blurredBackground\": true,\n    \"accessory\": true\n  }\n}",
        ),
        dir(
            "~/projects/spark/app",
            "~/projects/spark",
            "app",
            "3 items",
            "Directory",
            "UI Layer (Compiled at build time to native GPUI)\n\n  page.tsx            Launcher window & split preview\n  settings/page.tsx   Standalone 760x520 Settings window\n  i18n.ts             146 bilingual EN / zh-CN keys",
        ),
        file(
            "~/projects/spark/app/page.tsx",
            "~/projects/spark/app",
            "page.tsx",
            "14.8 KB",
            "TypeScript JSX",
            "file-code",
            "import { Column, Row, ScrollArea, Text } from '@draki/core';\nimport { GpuiGlass } from '@draki/gpui-core';\nimport { Motion, springs } from '@draki/motion';\n\nexport default function LauncherPage() {\n  return (\n    <GpuiGlass class=\"w-full h-full rounded-[22px]\">\n      <Motion spring={springs.snappy}>\n        <TriggerPill />\n      </Motion>\n      <SplitPreviewPane />\n    </GpuiGlass>\n  );\n}",
        ),
        file(
            "~/projects/spark/release-v0.1.1.zip",
            "~/projects/spark",
            "release-v0.1.1.zip",
            "28.4 MB",
            "ZIP Archive · 6 entries (Safe)",
            "archive",
            "Archive Central Directory (ZIP-Bomb Guard: OK)\nDeclared uncompressed: 72.1 MB · Ratio 2.5:1\n\n  [dir]  Spark.app/\n  [file] Spark.app/Contents/MacOS/spark        26.8 MB\n  [file] Spark.app/Contents/Info.plist          1.4 KB\n  [dir]  plugins/\n  [file] plugins/spark-plugin-github.wasm      64.2 KB\n  [file] plugins/spark-plugin-devtools.wasm    58.9 KB\n  [file] update-manifest-macos-aarch64.json     1.2 KB",
        ),
        file(
            "~/projects/notes.md",
            "~/projects",
            "notes.md",
            "1.8 KB",
            "Markdown",
            "file-text",
            "# Release v0.1.1 Benchmarks\n\n- Cold startup to first frame: ~38 ms (macOS Apple Silicon)\n- Fuzzy search across 4,000 items: < 1.2 ms\n- Idle RSS memory: ~34 MB (native GPUI, zero Chromium)\n- Differential update blockmap savings: 82% smaller downloads",
        ),
        dir(
            "~/docs",
            "~",
            "docs",
            "2 items",
            "Directory",
            "Documentation Folder\n\n  shortcuts.md    Vim / Leap & Alt+1..5 quick reference\n  security.md     WASM sandbox, Touch ID & SSRF guardrails",
        ),
        file(
            "~/docs/shortcuts.md",
            "~/docs",
            "shortcuts.md",
            "2.1 KB",
            "Markdown",
            "file-text",
            "# Keyboard Shortcuts\n\n- Up / Down         Move selection + live split preview\n- Enter             Run primary action or enter plugin\n- Tab / Right       Complete path or preview item\n- Esc               Insert -> Vim Normal -> Hide\n- 1..9 (Normal)     Leap directly to visible row\n- A S D F G         Trigger footer action slots 1..5\n- Alt+1..5          Run footer action from any mode",
        ),
        file(
            "~/docs/security.md",
            "~/docs",
            "security.md",
            "2.4 KB",
            "Markdown",
            "file-text",
            "# Security Model\n\n- WASM Plugins: Wasmtime epoch timeout + 64 MiB cap + default-deny HTTP\n- TOTP Vault: Argon2id + AES-256-GCM, 0o600 permissions, Touch ID ACL\n- ZIP Guard: Inspects central directory before inflating (blocks bombs & Zip-Slip)\n- Web Clipper: Validates every redirect hop against private/loopback IPs",
        ),
        dir(
            "~/Downloads",
            "~",
            "Downloads",
            "2 items",
            "Directory",
            "Downloads\n\n  Spark_0.1.1_aarch64.dmg        29.9 MB  macOS Installer\n  spark_0.1.1_amd64.deb          47.9 MB  Debian/Ubuntu Package",
        ),
        file(
            "~/Downloads/Spark_0.1.1_aarch64.dmg",
            "~/Downloads",
            "Spark_0.1.1_aarch64.dmg",
            "29.9 MB",
            "macOS Disk Image",
            "package",
            "Spark v0.1.1 · macOS Apple Silicon (aarch64)\n\nFile: Spark_0.1.1_aarch64.dmg\nSize: 29,953,923 bytes\nBlockmap: Spark_0.1.1_aarch64.dmg.blockmap (14.5 KB)\nUpdater: updater-plus HTTP Range differential ready",
        ),
        file(
            "~/Downloads/spark_0.1.1_amd64.deb",
            "~/Downloads",
            "spark_0.1.1_amd64.deb",
            "47.9 MB",
            "Debian Package",
            "package",
            "Spark v0.1.1 · Linux x86_64 (.deb)\n\nInstall:\n  sudo apt install ./spark_0.1.1_amd64.deb\n\nAlso available as .rpm and .AppDir.tar.gz on GitHub Releases.",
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
