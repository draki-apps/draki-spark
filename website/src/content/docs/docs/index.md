---
title: Spark Documentation
description: Complete user and architecture guide for Draki Spark — native GPUI desktop launcher for macOS, Windows, and Linux (GNOME Wayland & X11).
---

**Spark** is a fast, minimalist Spotlight-class desktop launcher built with
[Draki](https://draki-apps.github.io/draki/) and native **GPUI 0.3**.

Search indexing runs at **0ms Tier-1 speed (`p50 = 151 µs`, `p99 < 200 µs`, `0 B` net retained heap)** with pure-Rust zero-fork macOS app scanning, a 4 MiB LRU file cache, **WAL SQLite frecency + 2-launch latches**, fuzzy Mandarin
Pinyin ranking (`pinyin.bin`), Zsh-style query history (`Ctrl+R`, `Alt+↑/↓`, `Ctrl+E`), floating **Quick Notes (`/notes`)**, Numbat calculations (`= 128 * 4`), WCAG color contrast (`#1e293b vs #ffffff`), rich
file previews, external `locales/*.json` i18n catalogs, and foreground context
probes — paired with **38 toggleable `wasm32-wasip2`
plugins** running inside a default-deny Wasmtime component sandbox.

## Start Here

- **[Install & Platform Setup](./getting-started/install/)** — Install native
  packages on macOS, Windows 10/11, and Linux (GNOME Wayland & X11), configure
  global hotkeys, enable **Launch at Login**, and review optional Linux helpers.
- **[Keyboard Flow & Vim Leap](./getting-started/shortcuts/)** — Master the
  **Stacked Layered Context Switcher (`Tab ⇄`)**, Vim Normal/Insert mode, `1–9`
  row leaps, `'a–'z` Global Single-Letter Marks, and live inline OS controls.
- **[Files, Rich Preview & Archives](./features/files-and-preview/)** —
  Split-pane file browser, Quick Look / Win32 Shell / Freedesktop thumbnails,
  64-item File Buffer (`buf`) with Trash/Recycle Bin batch actions, and ZIP-bomb
  protection.
- **[Context Providers](./features/context-providers/)** — Finder / File
  Explorer / GNOME Files, live browsers (AppleScript, Chromium CDP, Firefox
  `mozLz40`), terminals (`proc_pidinfo`, Windows PEB, `/proc` + `tmux`), and
  paste restoration.
- **[Core & WASM Plugins](./features/plugins/)** — Trigger reference for core
  capabilities (`note`, `cb`, `=`, `mk`, `buf`) and all 38 bundled
  `wasm32-wasip2` plugins (including Quick AI BYOK + Local Ollama & WCAG
  contrast).
- **[Sync, TOTP Vault & Security](./features/sync-and-security/)** — Quick Notes
  conflict-safe Markdown WebDAV sync, OS Keychain / Credential Manager / GNOME
  Keyring secrets, HTTPS enforcement, password-manager clipboard exclusion, and
  `updater-plus` differential updates.
- **[GPUI 0.3 Browser Sandbox](./web-preview/)** — Try Spark compiled directly
  to `wasm32-unknown-unknown` inside your browser.

## Architecture at a Glance

| Layer                 | Crate / Path                                          | Responsibility                                                                                                                                                        |
| --------------------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Engine**       | `crates/spark-core` + `locales/*.json`                | 0ms app/Pinyin search, WAL `frecency.sqlite` (14d decay + 2-launch latches), Quick Notes, Numbat (`=`), password-excluded SQLite clipboard + OCR, `draki-plugin-i18n` |
| **Rich Preview**      | `crates/spark-preview`                                | Code highlighting, PDF/SVG/font/Office/ZIP previews, macOS Quick Look/PDFKit, Windows `IShellItemImageFactory`, Linux Freedesktop cache + `pdftoppm`/`rsvg`           |
| **Host Capabilities** | `crates/spark-cap-{fs,exec,secrets,browser,media,ax}` | Scoped FS/SQLite, command allowlists, Keychain / `advapi32` / `secret-tool`, CDP & `mozLz40` browser tabs, eyedropper/OCR, and macOS/Win32/GNOME window control       |
| **WASM Plugin Host**  | `crates/spark-plugin-host` + `plugins/spark-plugin-*` | Wasmtime `wasm32-wasip2` runtime hosting 38 data-only plugins (Quick AI BYOK + Local Ollama, WCAG Color, DevOps, Vault) + 45 bundled offline MDX guides               |
| **Desktop GPUI App**  | `app/` + `src/` + `ui/launcher/`                      | Draki compile-time TSX → native GPUI 0.3 shell, Stacked Context Switcher (`Tab ⇄`), 64×64 native icon cache, `draki-plugin-autostart`, and `updater-plus`             |
| **Browser Preview**   | `crates/spark-web-preview`                            | Pure-Rust GPUI 0.3 WebAssembly sandbox compiled via `gpui_platform_web` for GitHub Pages                                                                              |
