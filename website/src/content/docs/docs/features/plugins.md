---
title: Built-in & WASM Plugins
description: Complete trigger reference for Spark's 32 toggleable built-in plugins and 5 sandboxed wasm32-wasip2 plugins.
---

Every plugin in Spark is strictly **data-only**, asynchronous, and toggleable
independently from **Settings → Plugins** (`plugins_state.json`). Disabled
plugins execute zero code and consume zero CPU.

## Sandboxed WASM Plugins (`wasm32-wasip2`)

| Trigger                                              | Plugin            | Highlights                                                    |
| ---------------------------------------------------- | ----------------- | ------------------------------------------------------------- |
| `gh`                                                 | GitHub            | Live repos/issues search, `owner/repo` jump, clone URL        |
| `gpt` / `ai` / `claude` / `gemini` / `grok` / `pplx` | AI Chat & Models  | Start sessions with `@model` pinning and saved defaults       |
| `em`                                                 | Emoji & Symbols   | Bilingual English + Chinese search, copy glyph or codepoint   |
| `dev`                                                | Developer Toolkit | Offline `uuid`, `b64`, `url`, `sha256`, `color`, `ts`, `json` |
| `tr`                                                 | Quick Translate   | Auto `en↔zh-CN` / `en:ja` translation & dictionary lookups    |

## Built-in Plugins (32 Modules)

### System, Window & Productivity

| Trigger | Capability                                                                                                                                                           |
| ------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sys`   | 11 live inline OS controls (Dark Mode, Appearance, Wi-Fi, Mute, Volume, Dock auto-hide/position, hidden files, extensions, desktop icons, Keep Awake)                |
| `wm`    | macOS Window Manager (`left-half`, `right-half`, `maximize`, `almost-maximize`, `center`, `next-display`, `restore`, Chinese & English queries)                      |
| `win`   | Fuzzy Window Switcher across all normal app windows (unminimizes & raises via AX)                                                                                    |
| `menu`  | Frontmost App Menu Bar Search (depth <= 5, 250 ms budget, shortcut badges)                                                                                           |
| `ql`    | Quicklinks CRUD with dynamic `{query}` placeholders                                                                                                                  |
| `snip`  | Dynamic snippets (`{{date}}`, `{{time}}`, `{{uuid}}`, `{{clipboard}}`), interactive `${1:Name}` placeholders, plus VS Code / Cursor / Windsurf / Neovim JSONC import |
| `cb`    | SQLite WAL clipboard history + offline image OCR (macOS Vision / Windows WinRT / Linux Tesseract)                                                                    |
| `buf`   | Multi-file File Buffer for cross-folder batch actions                                                                                                                |

### Browser, Security & Cryptography

| Trigger | Capability                                                                                                                                              |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tab`   | Live open browser tabs across Chrome, Arc, Brave, Edge, Vivaldi & Safari                                                                                |
| `bm`    | Browser bookmarks across 7 browsers                                                                                                                     |
| `clip`  | Clean URL tracker stripper (`utm_*`, `fbclid`, `spm`, `vd_source`) & Markdown page clipper (with SSRF redirect validation)                              |
| `qr`    | Pure-Rust QR code generator auto-synced to active browser tab URL                                                                                       |
| `ocr`   | Screen region OCR & pure-Rust QR scanner (`otpauth://` routes directly into `otp add`)                                                                  |
| `otp`   | Encrypted TOTP vault (`Argon2id` + `AES-256-GCM`, Touch ID unlock, browser-matched `Current Site` boost, `pw` & `ed25519` generators)                   |
| `bw`    | Bitwarden vault search with browser-matched `Current Site` boost (passwords never leak to previews/toasts)                                              |
| `jwt`   | Offline JWT decoder (`alg: none` warning) & X.509 PEM/DER certificate inspector                                                                         |
| `hash`  | Crown single-pass streaming hashes (SHA-256, MD5, SHA-1, SHA-512, BLAKE2b-256, SM3), checksum verification, and Base64 with tiered file-size thresholds |

### Files, Developer & Cloud Operations

| Trigger         | Capability                                                                                                           |
| --------------- | -------------------------------------------------------------------------------------------------------------------- |
| `/` / `~` / `f` | Split-pane file browser, clickable breadcrumbs, Quick Look, rich previews                                            |
| `rg`            | Live Grep via `ripgrep` pinned to active Finder/Terminal directory                                                   |
| `zip`           | ZIP compress & password-encrypted archive with ZIP-bomb / Zip-Slip guards                                            |
| `img`           | Document scanner (perspective warp + paper whitening + red-seal clean), format converter & multi-image A4 PDF export |
| `pdf`           | Merge PDFs, extract text (with scanned-PDF OCR fallback), export page ranges to PNG                                  |
| `color`         | Screen eyedropper (`NSColorSampler` / `hyprpicker` / `xcolor`) + HEX / `0x` / CSS name / RGB / HSL / OKLCH converter |
| `case`          | Identifier case converter (`camelCase`, `snake_case`, `kebab-case`, `PascalCase`, `CONSTANT_CASE`)                   |
| `crate` / `npm` | Search crates.io & npm + inspect active `Cargo.toml` / `package.json` with 1-click in-place updates                  |
| `dk`            | Docker / Podman container start/stop/exec & image runner                                                             |
| `k8s`           | Local kubeconfig context switcher, namespace switcher, Pod exec & port-forward                                       |
| `port`          | Cross-platform listening TCP port inspector & safe SIGTERM/SIGKILL Port Killer                                       |
| `top` / `kill`  | Built-in cross-platform process monitor & terminator                                                                 |
| `ssh`           | Recursive `~/.ssh/config` parser (`Include` globs, `Host *` inheritance, `ProxyJump`)                                |
| `ts`            | Tailscale nodes, IPs, SSH & exit node switcher                                                                       |
| `code`          | Recent VS Code, Cursor & Zed workspaces                                                                              |
