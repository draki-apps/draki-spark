---
title: Install & Platform Setup
description: Install Spark on macOS, Linux (GNOME), or Windows, enable Launch at Login, and configure optional platform helpers.
---

Download prebuilt native packages from the [Download page](../../../download/)
or [GitHub](https://github.com/draki-apps/spark). Every official release bundles
`ripgrep` (`rg`), all 38 `wasm32-wasip2` plugins, SHA-256 checksums, and
`updater-plus 0.8.1` FastCDC differential `.blockmap` files (`--changing-last`).

## macOS (Apple Silicon)

1. Download `spark-macos-aarch64.dmg` (or `spark-macos-aarch64.app.tar.gz`).
2. Drag **Spark.app** into `/Applications`.
3. On first launch, choose whether to replace Spotlight on `Cmd+Space` (with
   guided Keyboard Settings or 1-click disable/restore) or bind `Alt+Space`,
   `Ctrl+Space`, or `Cmd+Shift+Space`.
4. Spark runs in macOS `Accessory` mode so it stays out of the Dock and
   `Cmd+Tab` switcher while remaining accessible on full-screen Spaces.

## Linux (x86_64 · GNOME Wayland & X11)

Install the Debian, RPM, or AppImage package:

```bash
# Debian / Ubuntu
sudo apt install ./spark-linux-x86_64.deb

# Fedora / RHEL
sudo dnf install ./spark-linux-x86_64.rpm
```

Spark automatically discovers XDG, **Flatpak** (`~/.var/app`,
`/var/lib/flatpak/exports/share/applications`), and **Snap**
(`/var/lib/snapd/desktop/applications`) apps and browser profiles. Install these
optional system packages to unlock full GNOME desktop parity:

- **Secrets (`otp`)**: `libsecret-tools` (`secret-tool`) for GNOME Keyring /
  Freedesktop Secret Service
- **Eyedropper & OCR Capture (`color`, `ocr`)**: `xdg-desktop-portal`
  (`org.freedesktop.portal.Screenshot`) with `gjs` or `python3` (PyGObject),
  plus `tesseract-ocr` (`tesseract`) and `wl-paste` / `xclip`
- **PDF & SVG Previews / Icons**: `poppler-utils` (`pdftoppm`) and
  `librsvg2-bin` (`rsvg-convert`)
- **Paste to Frontmost (`cb`, `snip`, `=`)**: `wtype` or `ydotool` on Wayland;
  `xdotool` on X11
- **Window Management (`wm`, `win`)**: `wmctrl`, `xdotool`, `xprop`, and
  `xrandr` on X11; on locked-down GNOME Wayland where `org.gnome.Shell.Eval` is
  disabled, install a D-Bus extension exposing
  `org.gnome.Shell.Extensions.Windows` (for `win`) or use an X11 / unlocked
  `Eval` session for tiling
- **System Controls (`sys`)**: `gsettings`, `nmcli`, `wpctl` (or `pactl`), and
  `systemd-inhibit`
- **Live Browser Tabs (`tab`)**: Launch Chromium browsers with
  `--remote-debugging-port=9222` (CDP); Firefox `mozLz40` live tabs work
  natively out of the box

## Windows (x86_64 · Windows 10 / 11)

- **Installer**: Run `spark-windows-x86_64-setup.exe` (NSIS installer with Start
  Menu entry and differential `updater-plus` support).
- **Portable**: Extract `spark-windows-x86_64.zip` and launch `spark.exe`.
- **Native Out-of-the-Box Integration**:
  - Start Menu `.lnk` / `.appref-ms`, `AppxManifest.xml` (`SystemApps` /
    `WindowsApps`), and `Program Files` `.exe` indexing with 64×64 Win32 Shell
    icons
  - Win32 Credential Manager (`advapi32` DPAPI) for encrypted vault keys
  - `IShellItemImageFactory` thumbnails, Win32 screen eyedropper, and native
    WinRT `Windows.Media.Ocr` (with `tesseract` fallback)
  - File Explorer (`Shell.Application`) active selection/folder & child-shell
    PEB CWD terminal context, `SendInput` `Ctrl+V` paste, DWM-compensated window
    tiling (`wm` / `win`), `wt` / `pwsh` / `powershell` terminal launching, and
    Recycle Bin batch trash (`buf`)
  - Native Firefox `mozLz40` live tabs, plus Chromium live tabs when launched
    with `--remote-debugging-port=9222`
- **Optional**: Install `7z` on `PATH` for password-encrypted (`AES256`) ZIP
  creation in `zip`.

## Launch at Login & In-App Differential Updates

Open **Settings → General** (`Cmd+,` on macOS, `Ctrl+,` on Windows/Linux):

- **Launch at Login (`draki-plugin-autostart`)**: Toggle **Launch at Login** to
  register `dev.draki.spark` with `--hidden` so Spark starts silently in the
  background when you sign in (macOS LaunchAgent, Windows Registry `Run`, or
  Linux XDG `~/.config/autostart`).
- **Software Updates (`updater-plus`)**: Click **Check for Updates** (or let
  Spark check on launch) to apply FastCDC `.blockmap` differential patches
  against your verified baseline package cache
  (`<cache_dir>/spark/updates/baseline/`), including atomic `codesign`-verified
  `Spark.app` swaps on macOS.

## Building from Source

Spark uses [mise](https://mise.jdx.dev) and Rust `1.100.1`
(`rust-toolchain.toml`):

```bash
mise install
pnpm install
mise run build-wasm-plugins
mise exec -- draki build --codegen-only
cargo run --release
```
