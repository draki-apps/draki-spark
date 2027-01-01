---
title: Spark Documentation
description: Complete user and architecture guide for Draki Spark — native GPUI desktop launcher for macOS, Linux (GNOME), and Windows.
---

**Spark** is a fast, minimalist Spotlight-class desktop launcher built with
[Draki](https://draki-apps.github.io/draki/) and native **GPUI 0.3**.

Search indexing, fuzzy Mandarin pinyin ranking, Numbat calculations, rich file
previews, active foreground context probes, and host capabilities stay 100%
GUI-free Rust, paired with **37 toggleable `wasm32-wasip2` plugins** running
inside a default-deny Wasmtime component sandbox.

## Start Here

- **[Install & Platform Setup](./getting-started/install/)** — Install native
  packages on macOS, Linux (GNOME Wayland & X11), and Windows 10/11, configure
  global hotkeys, enable **Launch at Login**, and review optional Linux helpers.
- **[Keyboard Flow & Vim Leap](./getting-started/shortcuts/)** — Master Vim
  Normal/Insert mode, `1–9` row leaps, `'a–'z` Global Single-Letter Marks,
  `A S D F G` / `Alt+1..5` footer slots, and live inline OS controls.
- **[Files, Rich Preview & Archives](./features/files-and-preview/)** —
  Split-pane file browser, Quick Look / Win32 Shell / Freedesktop thumbnails,
  64-item File Buffer (`buf`) with Trash/Recycle Bin batch actions, and ZIP-bomb
  protection.
- **[Context Providers](./features/context-providers/)** — Finder / File
  Explorer / GNOME Files, live browsers (AppleScript, Chromium CDP, Firefox
  `mozLz40`), terminals (`proc_pidinfo`, Windows PEB, `/proc`), and paste
  restoration.
- **[Core & WASM Plugins](./features/plugins/)** — Trigger reference for core
  capabilities and all 37 bundled `wasm32-wasip2` plugins across macOS, Windows,
  and Linux.
- **[Sync, TOTP Vault & Security](./features/sync-and-security/)** — WebDAV
  allowlist sync, Keychain / Win32 Credential Manager / GNOME Keyring TOTP
  vault, `draki-plugin-autostart`, and `updater-plus` cached-baseline
  differential updates.
- **[GPUI 0.3 Browser Sandbox](./web-preview/)** — Try Spark compiled directly
  to `wasm32-unknown-unknown` inside your browser.

## Architecture at a Glance

| Layer                 | Crate / Path                                          | Responsibility                                                                                                                                                  |
| --------------------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Engine**       | `crates/spark-core`                                   | Cross-platform app indexing, fuzzy + Pinyin ranking, Numbat calculator, File Buffer (`buf`), Marks (`mk`), SQLite clipboard + OCR, `ContextProviderRegistry`    |
| **Rich Preview**      | `crates/spark-preview`                                | Code highlighting, PDF/SVG/font/Office/ZIP previews, macOS Quick Look/PDFKit, Windows `IShellItemImageFactory`, Linux Freedesktop cache + `pdftoppm`/`rsvg`     |
| **Host Capabilities** | `crates/spark-cap-{fs,exec,secrets,browser,media,ax}` | Scoped FS/SQLite, command allowlists, Keychain / `advapi32` / `secret-tool`, CDP & `mozLz40` browser tabs, eyedropper/OCR, and macOS/Win32/GNOME window control |
| **WASM Plugin Host**  | `crates/spark-plugin-host` + `plugins/spark-plugin-*` | Wasmtime `wasm32-wasip2` runtime hosting 37 data-only plugins with epoch timeouts, memory caps, DNS SSRF guards, and bundled MDX help guides (`ui/help/docs/`)  |
| **Desktop GPUI App**  | `app/` + `src/`                                       | Draki compile-time TSX → native GPUI 0.3 shell, 64×64 native icon cache, `draki-plugin-autostart` (`--hidden`), and `updater-plus` differential auto-updater    |
| **Browser Preview**   | `crates/spark-web-preview`                            | Pure-Rust GPUI 0.3 WebAssembly sandbox compiled via `gpui_platform_web` for GitHub Pages                                                                        |
