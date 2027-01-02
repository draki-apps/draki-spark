---
title: Sync, TOTP Vault & Security
description: Quick Notes & allowlisted WebDAV sync over HTTPS with OS Keychain credentials, password-excluded clipboard OCR, WASM sandboxing, and differential updates.
---

Spark is engineered for local-first privacy with zero mandatory cloud accounts.

## Quick Notes & HTTPS WebDAV Sync

Configure any WebDAV endpoint in **Settings → Sync** to keep Quick Notes (`note`
/ `notes` / `memo`) and preferences synced across macOS, Windows, and Linux:

- **OS Keychain Credentials & HTTPS Enforcement**: WebDAV passwords and BYOK AI
  API keys are stored exclusively in native OS credential stores — never written
  in plaintext to `webdav.json` (`0o600` on Unix). HTTPS is enforced by default
  (with explicit opt-in restricted to loopback or trusted RFC1918 LAN hosts).
- **Floating Quick Notes (`/notes`) & ETag WebDAV Sync**: The dedicated
  translucent GPUI glass window supports clickable Markdown checklists, `#tag`
  filtering, and Daily Note (`CmdOrCtrl+D`). Cross-device sync uses HTTP ETag
  `If-Match` / `412 Precondition Failed` checks and preserves divergent edits as
  non-destructive `.conflict-*.md` copies rather than overwriting data.
- **Strict Config Allowlist**: Only explicitly allowlisted JSON config files
  (`plugins_state.json`, `hotkey.json`, `plugin_hotkeys.json`,
  `browser_sources.json`, `snippets.json`, `quicklinks.json`, `web_search.json`,
  `preferences.json`, and ciphertext `totp_vault.enc.json`) are synced. SQLite
  clipboard/frecency databases, baseline caches, and `marks.json` stay local.
- **Safe Atomic Restore**: Pulling validates `schema_version`, enforces a 16 MiB
  streaming body cap, backs up existing files to `.webdav-backup/`, restores
  atomically, and hot-reloads live settings immediately.

## Password-Manager Excluded Clipboard & Local OCR (`cb`)

- **WAL SQLite Storage**: Text and image clips persist locally in WAL SQLite for
  0ms search via `cb` (`Alt+Cmd+V` / `Ctrl+Shift+V`).
- **Password-Manager Conceal Exclusion**: Spark inspects platform pasteboard
  markers (`org.nspasteboard.ConcealedType`, `TransientType`,
  `ExcludeClipboardContentFromMonitorProcessing`, and known password-manager
  owners such as 1Password, Bitwarden, and Keychain) so copied secrets are never
  recorded.
- **Offline Screenshot OCR**: Background image text extraction runs 100% locally
  via Apple Vision (macOS), WinRT `Windows.Media.Ocr` (Windows), and
  `xdg-desktop-portal` + `tesseract` (Linux GNOME).

## Cross-Platform OS Secret Stores & Encrypted TOTP Vault (`otp`)

- Stored at `<config_dir>/totp_vault.enc.json` (`0o600` on Unix) encrypted with
  **Argon2id** key derivation and **AES-256-GCM**.
- Derived unlock keys, WebDAV passwords, and BYOK AI keys (`spark-cap-secrets`)
  use native OS credential stores:
  - **macOS**: **Keychain** (`Security.framework`) with atomic upsert and Touch
    ID / passcode ACL support.
  - **Windows**: Native Win32 **Credential Manager** (`advapi32` DPAPI generic
    credentials under `dev.draki.spark:<service>:<account>`), with volatile
    in-place zeroization of raw `CredReadW` buffers before `CredFree`.
  - **Linux (GNOME)**: **GNOME Keyring / Freedesktop Secret Service** via
    `secret-tool` (`libsecret-tools`), piping secrets exclusively over `stdin`
    under a bounded 10-second timeout.

## Launch at Login & Differential Updates (`updater-plus 0.8.1`)

- **Launch at Login (`draki-plugin-autostart`)**: Registers `dev.draki.spark`
  with `--hidden` across macOS LaunchAgents, Windows Registry `Run`, and Linux
  XDG `~/.config/autostart`, redacting local filesystem paths from UI errors.
- **Differential Updates (`updater-plus 0.8.1`)**: Applies SHA-256 + Ed25519
  verified FastCDC `.blockmap` patches with `--changing-last` packing and
  `.app.tar.zst` support against a bounded 1-archive baseline cache
  (`<cache_dir>/spark/updates/baseline/`), with symlink-hardened atomic
  rollback on macOS.
