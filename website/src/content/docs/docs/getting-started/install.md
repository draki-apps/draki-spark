---
title: Install & Platform Setup
description: Install Spark v0.1.1 on macOS, Linux, or Windows and configure your global summon hotkey.
---

Download prebuilt native packages from the [Download page](../../../download/)
or [GitHub Releases](https://github.com/draki-apps/spark/releases/tag/v0.1.1).

## macOS (Apple Silicon)

1. Download `spark-macos-aarch64.dmg`.
2. Drag **Spark.app** into `/Applications`.
3. On first launch, choose whether to replace Spotlight on `Cmd+Space` (with
   guided Keyboard Settings or 1-click disable/restore) or bind `Alt+Space`,
   `Ctrl+Space`, or `Cmd+Shift+Space`.
4. Spark runs in macOS `Accessory` mode so it stays out of the Dock and
   `Cmd+Tab` switcher while remaining accessible on full-screen Spaces.

## Linux (x86_64)

Install the Debian or RPM package:

```bash
# Debian / Ubuntu
sudo apt install ./spark-linux-x86_64.deb

# Fedora / RHEL
sudo dnf install ./spark-linux-x86_64.rpm
```

Optional system tools unlocked automatically when present on `PATH`:

- `rg` (ripgrep) for Live Grep (`rg`)
- `tesseract` for offline screenshot & PDF OCR
- `hyprpicker` / `xcolor` / `zenity` for screen color eyedropper
- `zip` / `unzip`, `pdftotext` / `pdfunite` for archive and PDF plugins

## Windows (x86_64)

- **Installer**: Run `spark-windows-x86_64-setup.exe` (NSIS installer with Start
  Menu entry and differential `updater-plus` support).
- **Portable**: Extract `spark-windows-x86_64.zip` and launch `spark.exe`.
- Optional: install `7z` on `PATH` for password-encrypted ZIP archives; WinRT
  OCR works natively on Windows 10/11 with `tesseract` fallback.

## Building from Source

Spark uses [mise](https://mise.jdx.dev) and Rust `1.100.1`
(`rust-toolchain.toml`):

```bash
mise install
pnpm install
just build-wasm
just codegen
cargo run --release
```

:::tip[Standalone Settings Window] Open Settings anytime with `Cmd+,` (macOS) or
`Ctrl+,` (Linux/Windows) to switch themes, change language (`English` /
`简体中文`), manage plugins, import VS Code snippets, or configure WebDAV sync.
:::
