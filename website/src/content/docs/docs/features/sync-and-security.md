---
title: Sync, TOTP Vault & Security
description: Self-hosted WebDAV sync allowlist, Argon2id + AES-256-GCM TOTP encryption, Touch ID ACL, WASM sandboxing, and verified differential updates.
---

Spark is engineered for local-first privacy with zero mandatory cloud accounts.

## WebDAV Configuration Sync

Configure any WebDAV endpoint in **Settings → WebDAV** to keep preferences
synced across macOS, Linux, and Windows:

- **Strict Allowlist**: Only explicitly allowlisted JSON config files
  (`preferences.json`, `plugins_state.json`, `quicklinks.json`, `snippets.json`,
  `hotkeys.json`, `browser_sources.json`, plus encrypted `totp_vault.enc.json`)
  are synced.
- **Excluded by Design**: `webdav.json` credentials, SQLite clipboard databases,
  preview caches, and plugin secrets are never uploaded.
- **Safe Atomic Restore**: Pulling validates `schema_version`, enforces a 16 MiB
  streaming body cap, backs up existing files to `.webdav-backup/`, restores
  atomically (with `0o600` permissions on Unix for encrypted vault data), and
  reloads live settings immediately.

## Encrypted TOTP Vault (`otp`)

- Stored at `<config_dir>/totp_vault.enc.json` (`0o600` on Unix) encrypted with
  **Argon2id** key derivation and **AES-256-GCM**.
- On macOS, the vault key is protected via **Security.framework** with a
  biometry-or-passcode ACL (Touch ID) rather than CLI password flags.
- Auto-locks after 15 minutes of inactivity or immediately via `otp lock`.
  Passwords and secrets never appear in subtitles, previews, logs, or toast
  notifications.

## Differential Updates (`updater-plus`)

- Releases publish per-platform manifests (`update-manifest-{platform}.json`)
  and `.blockmap` files alongside every installer.
- Downloads are restricted to official GitHub release hosts across every
  redirect hop, verified against SHA-256 (and optional Ed25519
  `SPARK_UPDATER_VERIFYING_KEY`), and launched strictly via argument vectors
  with zero shell interpolation.
