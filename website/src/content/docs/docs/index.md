---
title: Spark Documentation
description: Complete user and architecture guide for Draki Spark — native GPUI desktop launcher for macOS, Linux, and Windows.
---

**Spark** is a fast, minimalist Spotlight-class desktop launcher built with
[Draki](https://draki-apps.github.io/draki/) and native **GPUI 0.3**.

Search indexing, fuzzy pinyin ranking, Numbat calculations, rich file previews,
and all 32 built-in plugins stay 100% GUI-free Rust. External extensions run
inside a Wasmtime `wasm32-wasip2` sandbox with strict memory, timeout, and
network allowlist controls.

## Start Here

- **[Install & Platform Setup](./getting-started/install/)** — Install native
  packages on macOS, Linux, and Windows, and configure `Cmd+Space` or
  `Alt+Space`.
- **[Keyboard Flow & Vim Leap](./getting-started/shortcuts/)** — Master Vim
  Normal/Insert mode, `1–9` row leaps, `A S D F G` / `Alt+1..5` footer slots,
  and live inline OS controls.
- **[Files, Rich Preview & Archives](./features/files-and-preview/)** —
  Split-pane file browser, clickable breadcrumbs, Quick Look, PDF/font previews,
  and ZIP-bomb protection.
- **[Context Providers](./features/context-providers/)** — Finder, Browser,
  Terminal, and Editor foreground probes.
- **[Built-in & WASM Plugins](./features/plugins/)** — Trigger reference for all
  32 built-in and 5 sandboxed WASM plugins.
- **[Sync, TOTP Vault & Security](./features/sync-and-security/)** — WebDAV
  allowlist sync, Touch ID TOTP vault, and `updater-plus` differential updates.
- **[GPUI 0.3 Browser Sandbox](./web-preview/)** — Try Spark compiled directly
  to `wasm32-unknown-unknown` inside your browser.

## Architecture at a Glance

| Layer                | Crate / Path                   | Responsibility                                                                                                                                             |
| -------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Engine**      | `crates/spark-core`            | Fuzzy + Mandarin pinyin ranking, Numbat calculator, rich file previews, SQLite clipboard + OCR, unified `ContextProviderRegistry`, WebDAV config sync      |
| **Built-in Plugins** | `crates/spark-plugins-builtin` | 32 toggleable first-party plugins (Window Manager, Browser Tabs, QR, TOTP Vault, Docker, Kubernetes, SSH, Ports, Hash/Base64, PDF, Image Scan, Crates/npm) |
| **WASM Plugin Host** | `crates/spark-plugin-host`     | Wasmtime `wasm32-wasip2` component runtime with epoch interruption, 32–64 MiB cap, SSRF blocklist, and `0o600` KV storage                                  |
| **Desktop GPUI App** | `app/` + `src/`                | Draki compile-time TSX → native GPUI 0.3 launcher, standalone Settings window (`draki-plugin-multi-window`), `@draki/i18n`, `updater-plus`                 |
| **Browser Preview**  | `crates/spark-web-preview`     | Pure-Rust GPUI 0.3 WebAssembly sandbox compiled via `gpui_platform_web` for GitHub Pages                                                                   |
