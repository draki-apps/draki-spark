---
title: Core & WASM Plugins
description: Complete trigger reference for Spark's core Rust capabilities and 38 toggleable sandboxed wasm32-wasip2 plugins across macOS, Windows, and Linux.
---

Every plugin in Spark is strictly **data-only**, asynchronous, and toggleable
independently from **Settings → Plugins** (`plugins_state.json`). Disabled
plugins execute zero code and consume zero CPU, and every capability ships with
a compiled offline MDX guide under **Settings → Help** localized via external
`locales/*.json` catalogs.

## Core Engine Capabilities

| Trigger                           | Capability                    | Highlights                                                                                                                     |
| --------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| _(plain text)_ / `=`              | 0ms Search, Frecency & Calc   | WAL `frecency.sqlite` (14d decay + 2-launch latches), 20,992-char Pinyin, 64×64 native icons, and Numbat math (`= 128 * 4`)    |
| `note` / `notes` / `memo`         | Quick Notes & WebDAV Sync     | Instant Markdown scratchpad, `#tag` filtering (`note #work`), split preview, and HTTPS + OS Keychain conflict-safe WebDAV sync |
| `mk` / `'`                        | Global Single-Letter Marks    | Pin up to 26 folders, files, apps, or URLs to `'a–'z` slots with query-bar chips and two-keystroke Vim jumps                   |
| `gg` / `ddg` / `wiki` / `yt`      | Web Search                    | Spring-animated branded logo pills plus custom search templates (`web_search.json`)                                            |
| `cb` (`Alt+Cmd+V`/`Ctrl+Shift+V`) | Clipboard & Image OCR History | Local WAL SQLite, password-manager exclusion, Vision / WinRT / Tesseract image OCR, and paste-to-frontmost (`⌘V` / `Ctrl+V`)   |
| `/` / `~` / `C:\` / `f` / `buf`   | Files, Stacked Ring & Buffer  | Split previews, explicit Stacked Context Switcher (`Tab ⇄` `Files` / `rg` / `crate`), and 64-item batch copy/move/zip/trash    |

## Bundled Sandboxed WASM Plugins (38 `wasm32-wasip2` Modules)

### System, Window & Productivity

| Trigger      | Plugin            | Cross-Platform Highlights                                                                                                                             |
| ------------ | ----------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `sys`        | System            | Live inline OS switches across macOS (11 controls), Windows (9 controls: theme, Wi-Fi, audio, Explorer, Keep Awake), and Linux GNOME (7 controls)     |
| `wm`         | Window Management | 12 bilingual tiling & multi-display presets via macOS AX, Win32 + DWM invisible-border compensation, GNOME Shell `Eval`, and X11 `wmctrl` / `xdotool` |
| `win`        | Window Switcher   | Fuzzy-search and unminimize/focus open windows across macOS AX, Win32 `EnumWindows`, GNOME `Extensions.Windows` / `Eval`, and X11                     |
| `menu`       | Menu Bar Search   | Flatten and invoke frontmost app menu items with shortcut badges (live menu walk via macOS `AXMenuBar`)                                               |
| `ql`         | Quicklinks        | Saved URL and local path templates with `{query}` substitution                                                                                        |
| `snip`       | Snippets          | Dynamic `{date}` / `{time}` / `{clipboard}` tokens, interactive `$1` / `${1:Name}` forms, editor import, and direct paste-to-frontmost                |
| `em`         | Emoji             | Offline bilingual English + Chinese Unicode emoji and codepoint search                                                                                |
| `tr`         | Translate         | Auto `en↔zh-CN` / custom language-pair translation and English dictionary lookups                                                                     |
| `gpt` / `ai` | Quick AI & Models | `gpt summarize`, `gpt fix`, and `@ollama` offline local daemon (`127.0.0.1:11434`) alongside Keychain-backed BYOK & `@model` sessions                 |

### Browser, Security & Cryptography

| Trigger | Plugin          | Cross-Platform Highlights                                                                                                                                             |
| ------- | --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tab`   | Browser Tabs    | Live open tabs via macOS AppleScript, Windows/Linux Chromium CDP (`--remote-debugging-port=9222` / `DevToolsActivePort`), and native Firefox `mozLz40`                |
| `bm`    | Bookmarks       | Fuzzy-search Chrome, Chromium, Arc, Brave, Edge, Vivaldi & Firefox bookmarks across macOS, Windows, and Linux (including Flatpak & Snap)                              |
| `hist`  | Browser History | Search deduplicated recent history across Chromium browsers & Firefox (macOS, Windows, Linux Flatpak/Snap) plus Safari (macOS)                                        |
| `clip`  | Web Clipper     | Strip 32+ URL trackers (`utm_*`, `fbclid`, `spm`, `vd_source`) and clip pages as Markdown with DNS SSRF validation                                                    |
| `qr`    | QR Code         | Pure-Rust QR matrix generator synced automatically to the active browser tab URL                                                                                      |
| `ocr`   | OCR & QR        | Region capture & OCR via macOS Vision, Windows WinRT `Windows.Media.Ocr`, and Linux `xdg-desktop-portal` (`gjs`/`python3`) + `tesseract`; `otpauth://` routing        |
| `otp`   | TOTP Vault      | `Argon2id` + `AES-256-GCM` vault backed by macOS Keychain (Touch ID), Windows Credential Manager (`advapi32`), and GNOME Keyring (`secret-tool`), plus `pw`/`ed25519` |
| `bw`    | Bitwarden       | Vault login search via `bw` CLI with active-site priority boost and on-demand secret copy                                                                             |
| `jwt`   | JWT & Certs     | Offline JWT claims decoder and X.509 PEM/DER certificate inspector (`cert` alias + preview provider)                                                                  |
| `hash`  | Hash & Base64   | Streaming SHA-256, MD5, SHA-1, SHA-512, BLAKE2b-256, SM3, checksum verification, and Base64                                                                           |

### Files, Developer & Cloud Operations

| Trigger         | Plugin           | Cross-Platform Highlights                                                                                                                     |
| --------------- | ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| `proj`          | Editor Projects  | Reopen recent VS Code, Cursor, Windsurf, Zed, and JetBrains workspaces across macOS, Windows (`%APPDATA%` / `%LOCALAPPDATA%`), and Linux      |
| `rg`            | Live Grep        | Context-pinned `ripgrep` across Finder, File Explorer, GNOME Files, and active terminals                                                      |
| `zip`           | Archive          | Standard & password-encrypted ZIPs (`zip`/`unzip` on Unix; PowerShell & `7z` `AES256` on Windows) with ZIP-bomb / Zip-Slip guards             |
| `img`           | Image Tools      | Offline perspective document dewarp, red-seal removal, format convert, 1920px resize, EXIF strip, and A4 PDF merge                            |
| `pdf`           | PDF Tools        | Merge PDFs, extract text (with automatic OCR fallback), and export page ranges to PNG                                                         |
| `color`         | Color & Contrast | Screen eyedropper (`NSColorSampler` / Win32 / GNOME Portal), HEX/RGB/HSL/OKLCH converter, and WCAG 2.1 AA/AAA contrast (`#1e293b vs #ffffff`) |
| `case`          | Case Converter   | Offline identifier conversion across `camelCase`, `snake_case`, `PascalCase`, `kebab-case`, `CONSTANT_CASE` & more                            |
| `dev`           | Devtools         | Offline `uuid`, `b64`, `url`, `sha256`, `color`, `ts`, and `json` formatter                                                                   |
| `gh`            | GitHub           | Search repositories, `issue:`, `pr:`, or jump straight to `owner/repo`                                                                        |
| `crate` / `npm` | Package Registry | Search crates.io & npm and audit/update `Cargo.toml` or `package.json` in place                                                               |
| `dk`            | Docker           | Docker / Podman containers, images, logs & shell exec (`Terminal`, `wt`/`pwsh`/`powershell`, `ptyxis`/`kgx`/`gnome-terminal`)                 |
| `k8s`           | Kubernetes       | Context/namespace switcher, Pod shell exec, logs & `kubectl port-forward`                                                                     |
| `ssh`           | SSH Connect      | Recursive `~/.ssh/config` parser (`Include` depth 4, `ProxyJump`) launching your detected terminal across macOS, Windows, and Linux           |
| `port`          | Port Killer      | Cross-platform listening TCP/UDP port inspector (`lsof`, `ss`, `netstat` + `tasklist`) & safe termination                                     |
| `top` / `kill`  | Process Manager  | Host CPU/memory monitor (`sysctl`/`vm_stat`, `/proc`, PowerShell CIM) & process signaling (`kill` / `taskkill`)                               |
| `ts`            | Tailscale        | Search tailnet peers, copy IPv4/IPv6, or open MagicDNS HTTPS                                                                                  |
| `tmux`          | tmux             | Expose focused `tmux` pane `pane_current_path` as active context and switch panes (macOS & Linux)                                             |
