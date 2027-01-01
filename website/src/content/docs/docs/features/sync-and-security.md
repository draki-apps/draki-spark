---
title: Sync, TOTP Vault & Security
description: Self-hosted WebDAV sync allowlist, cross-platform OS credential stores, Launch at Login, WASM sandboxing, and cached-baseline differential updates.
---

Spark is engineered for local-first privacy with zero mandatory cloud accounts.

## WebDAV Configuration Sync

Configure any WebDAV endpoint in **Settings → Sync** to keep preferences synced
across macOS, Linux, and Windows:

- **Strict 9-File Allowlist**: Only explicitly allowlisted JSON config files
  (`plugins_state.json`, `hotkey.json`, `plugin_hotkeys.json`,
  `browser_sources.json`, `snippets.json`, `quicklinks.json`, `web_search.json`,
  `preferences.json` — including `launch_at_login` and `auto_check_updates` —
  plus ciphertext `totp_vault.enc.json`) are synced.
- **Excluded by Design**: `webdav.json` credentials (`0o600` on Unix), SQLite
  clipboard databases, preview/updater baseline caches, `marks.json`, and OS
  keychain secrets are never uploaded.
- **Safe Atomic Restore**: Pulling validates `schema_version`, enforces a 16 MiB
  streaming body cap, backs up existing files to `.webdav-backup/`, restores
  atomically (`0o600` on Unix for encrypted vault data), and hot-reloads live
  settings immediately.

## Cross-Platform OS Secret Stores & Encrypted TOTP Vault (`otp`)

- Stored at `<config_dir>/totp_vault.enc.json` (`0o600` on Unix) encrypted with
  **Argon2id** key derivation and **AES-256-GCM**.
- Derived unlock keys and plugin secrets (`spark-cap-secrets`) use native OS
  credential stores rather than plaintext files or CLI argument flags:
  - **macOS**: **Keychain** (`Security.framework`) with atomic upsert and Touch
    ID / passcode ACL support.
  - **Windows**: Native Win32 **Credential Manager** (`advapi32` DPAPI generic
    credentials under `dev.draki.spark:<service>:<account>`), with volatile
    in-place zeroization of raw `CredReadW` buffers before `CredFree`.
  - **Linux (GNOME)**: **GNOME Keyring / Freedesktop Secret Service** via
    `secret-tool` (`libsecret-tools`), piping secrets exclusively over `stdin`
    under a bounded 10-second timeout.
- Auto-locks after inactivity or immediately on demand; passwords and secrets
  never appear in subtitles, previews, logs, or toast notifications.

## Launch at Login (`draki-plugin-autostart`)

- Toggle **Launch at Login** in **Settings → General** to register
  `dev.draki.spark` across macOS LaunchAgents, Windows Registry `Run`, and Linux
  XDG `~/.config/autostart` with `--hidden` (`--minimized` also recognized) so
  Spark starts silently in the background on sign-in.
- Live OS registration reconciles automatically whenever Settings opens, while
  any backend error messages strip local executable and home directory paths
  before display.

## Differential Updates (`updater-plus`)

- Releases publish per-platform manifests (`update-manifest-{platform}.json`)
  and FastCDC v2 `.blockmap` files alongside every installer—including
  deterministic rsyncable `spark-macos-aarch64.app.tar.gz` bundles on macOS.
- **Verified Baseline Cache**: Spark maintains a bounded 1-archive SHA-256
  verified baseline cache under `<cache_dir>/spark/updates/baseline/` (or
  `$SPARK_CONFIG_DIR/updates/baseline/`) so differential downloads patch cleanly
  against the exact verified archive for your active version and platform.
- **Zero-Shell Verification & Atomic Bundle Swap**: Downloads enforce HTTPS
  GitHub release hosts across every redirect hop and verify SHA-256 + Ed25519
  signatures (`SPARK_UPDATER_VERIFYING_KEY`). On macOS, `.app.tar.gz` updates
  reject path/symlink traversal, verify `codesign` designated-requirement parity
  against the running bundle, and atomically swap `Spark.app` in place (with
  automatic rollback on failure).
