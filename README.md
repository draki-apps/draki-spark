# Spark

Fast, minimalist Spotlight-class desktop launcher for **macOS**, **Windows**, and **Linux (GNOME Wayland & X11)** built with [Draki](https://github.com/draki-apps/draki) and native **GPUI**. Search, ranking, and plugins stay GUI-free Rust; plugins are strictly **data-only**, asynchronous, and toggleable on demand — zero UI trees from plugins, zero work when disabled.

Licensed under GNU General Public License v2.0 (`GPL-2.0-only`). See [LICENSE](LICENSE).

## Highlights

- **Core Launcher Platform ("Base + 37 Toggleable WASM Plugins")**: Native app & system command indexing, files & 64-item File Buffer (`buf`), Global Single-Letter Marks (`mk` / `'`), Numbat calculator/unit conversion, web search, SQLite clipboard + OCR history, and 37 sandboxed `wasm32-wasip2` plugins — every capability can be switched ON or OFF independently (`plugins_state.json`).
- **3-OS Desktop Parity (macOS · Windows 10/11 · Linux GNOME)**:
  - **Apps & Icons**: macOS `.app` & System Settings; Windows Start Menu `.lnk`, `AppxManifest.xml` (`SystemApps` / `WindowsApps`), and `.exe` indexing with 64×64 Win32 Shell icons; Linux XDG, **Flatpak**, and **Snap** `.desktop` discovery with `Exec=` deduplication, `gsettings` icon themes, and `rsvg-convert` caching.
  - **Foreground Context & Paste**: Captures selections and working directories from Finder / File Explorer (`Shell.Application`) / GNOME Files (`org.freedesktop.FileManager1`) and active terminals (`proc_pidinfo` / Windows PEB CWD / Linux `/proc/<pid>/cwd` + `tmux`), plus direct paste restoration (`⌘V`, Win32 `SendInput` `Ctrl+V`, and `wtype` / `ydotool` / `xdotool`).
  - **Window & System Control**: 12-preset Window Management (`wm`) and Window Switcher (`win`) across macOS Accessibility, Win32 + DWM border compensation, GNOME Shell (`org.gnome.Shell.Extensions.Windows` / `Eval`), and X11 (`wmctrl` / `xdotool`), plus live inline OS toggles (`sys`).
  - **Secrets, Media & Browsers**: Keychain / Win32 Credential Manager (`advapi32`) / GNOME Keyring (`secret-tool`), native eyedroppers & OCR (`NSColorSampler` + Vision, Win32 `GetPixel`/`BitBlt` + WinRT `Windows.Media.Ocr`, `xdg-desktop-portal` + `tesseract`), and live browser tabs via AppleScript, Chromium CDP (`--remote-debugging-port=9222` / `DevToolsActivePort`), and native Firefox `mozLz40` session stores.
- **Power-User File Workflows & Rich Split Preview**: Live `/` / `~` / `C:\` directory browsing with `Tab` tool ring (`Files` → `rg` → `crate` / `npm`), syntax-highlighted code (`syntect`), PDF/SVG/font/ZIP previews, Quick Look (`⌘Y` on macOS), Windows `IShellItemImageFactory` thumbnails, Linux Freedesktop cache + `pdftoppm` / `rsvg-convert`, and **File Buffer (`buf`)** batch copy/move/zip/trash (Finder Trash, Windows Recycle Bin, `gio trash`).
- **Launch at Login (`draki-plugin-autostart`) & Differential Updates (`updater-plus`)**:
  - **Launch at Login**: Toggle in **Settings → General** to register `dev.draki.spark` with `--hidden` silent startup across macOS LaunchAgents, Windows Registry, and Linux XDG autostart (reconciled live on Settings open).
  - **Verified Differential Updates**: FastCDC `.blockmap` differential patching against a bounded 1-archive verified baseline cache (`<cache_dir>/spark/updates/baseline/` or `$SPARK_CONFIG_DIR/updates/baseline/`), HTTPS GitHub release host pinning, SHA-256 + Ed25519 verification, and `codesign`-verified atomic `Spark.app` bundle swaps from `.app.tar.gz` on macOS.
- **Sandboxed Async Data-Only WASM Plugins (`wasm32-wasip2`)**: Wasmtime component model with epoch interruption, memory caps, default-deny HTTPS domain allowlists with DNS SSRF validation, scoped filesystem/command capabilities, and bundled MDX help guides in **Settings → Help**.

## Install & Build

[mise](https://mise.jdx.dev) installs the `draki` CLI pinned in `mise.toml`. Rust toolchain (`1.100.1` + `wasm32-wasip2`) comes from `rust-toolchain.toml`.

```bash
mise install
pnpm install
mise run build-wasm-plugins
mise exec -- draki build --codegen-only
```

Run Spark locally:

```bash
mise run dev
```

### Optional Linux (GNOME) Helpers

- `libsecret-tools` (`secret-tool`) for GNOME Keyring / Secret Service (`otp`)
- `xdg-desktop-portal` + `gjs` or `python3` (PyGObject) for portal eyedropper & interactive OCR region capture (`color`, `ocr`), plus `tesseract`
- `poppler-utils` (`pdftoppm`) & `librsvg2-bin` (`rsvg-convert`) for PDF page & SVG icon/thumbnail rendering
- `wtype` or `ydotool` (Wayland) / `xdotool` (X11) for paste-to-frontmost (`cb`, `snip`, `=`)
- `wmctrl`, `xdotool`, `xprop`, `xrandr` on X11, or `org.gnome.Shell.Extensions.Windows` / unlocked `org.gnome.Shell.Eval` on GNOME Wayland (`wm`, `win`)

## Key Triggers & Plugins

| Trigger | Capability | Runtime | Cross-Platform Notes |
| --- | --- | --- | --- |
| *(plain text)* | Apps, Files, Calc, System | Core | Fuzzy + Pinyin ranking, Numbat math/units, 64×64 native icons |
| `mk` / `'` | Global Single-Letter Marks | Core | Pin up to 26 folders, files, apps, or URLs to `'a`–`'z` |
| `gg` / `ddg` / `wiki` / `yt` | Web Search | Core | Animated logo pills + custom search engines |
| `cb` / `Alt+Cmd+V` (`Ctrl+Shift+V`) | Clipboard History | Core | WAL SQLite, password-manager exclusion, background image OCR |
| `/` / `~` / `C:\` / `f` / `buf` | Files & File Buffer | Core | Split preview, Quick Look / Shell / Freedesktop thumbnails, batch trash |
| `sys` | System Controls | WASM | Live inline switches on macOS (11), Windows (9), and Linux GNOME (7) |
| `wm` / `win` | Window Manager & Switcher | WASM | macOS AX, Win32 + DWM compensation, GNOME Shell / X11 |
| `menu` | Menu Bar Search | WASM | Frontmost app menu hierarchy search (`AXMenuBar` on macOS) |
| `bm` / `hist` / `tab` | Bookmarks, History & Live Tabs | WASM | Chromium (CDP `9222`), Firefox (`mozLz40`), Safari; Flatpak & Snap |
| `proj` | Editor Projects | WASM | Recent VS Code, Cursor, Windsurf, Zed & JetBrains workspaces |
| `otp` / `bw` | TOTP Vault & Bitwarden | WASM | Argon2id + AES-256-GCM (`Keychain` / `advapi32` / `secret-tool`) & `bw` CLI |
| `color` / `ocr` / `qr` / `clip` | Eyedropper, OCR, QR & Clipper | WASM | Native screen sampler, Vision / WinRT / Portal+Tesseract OCR, Markdown clip |
| `dk` / `k8s` / `ssh` / `ts` / `tmux` | Containers, K8s, SSH & Tailscale | WASM | Auto-launches Terminal / Ghostty / iTerm2, `wt`/`pwsh`/`powershell`, `ptyxis`/`kgx`/`gnome-terminal` |
| `top` / `kill` / `port` | Processes & Port Killer | WASM | Cross-platform CPU/RAM monitor & TCP/UDP listener termination |
| `rg` / `crate` / `npm` | Live Grep & Package Registry | WASM | Context-pinned `ripgrep` & `Cargo.toml` / `package.json` audit |
| `zip` / `img` / `pdf` / `hash` / `jwt` | Archives, Scan, PDF & Crypto | WASM | ZIP-bomb guard, doc dewarp, PDF merge/OCR, streaming hashes, X.509 |
| `gpt` / `gh` / `em` / `dev` / `tr` / `snip` / `ql` / `case` | AI, GitHub, Devtools & Text | WASM | `@model` AI chat, GitHub search, bilingual emoji, offline utilities, snippets |

## Keyboard Shortcuts

- `↑` / `↓` (or Vim Normal `j` / `k`, `1`–`9` Leap): Move selection and update split preview live
- `↵` / `⌘↵`: Open / activate selected row (or paste directly into frontmost app)
- `→` / `⌘→` / `Tab`: Preview file/folder, drill into directory / lazy sub-list, or cycle active folder tools
- `←` / `⌘←`: Step up to parent folder, close preview, or exit active trigger
- `⌘R` / `Ctrl+R`: Reveal and select item in Finder / File Explorer / GNOME Files
- `⇧⌘C`: Copy path or primary text payload
- `⌘⇧B` / `Alt+B`: Stage/unstage file or folder in the 64-item File Buffer (`buf`)
- `Alt+Cmd+V` (macOS) / `Ctrl+Shift+V` (Linux/Windows): Jump directly into Clipboard History
- `⌘,` (macOS) / `Ctrl+,` (Linux/Windows): Open Settings (`General`, `Hotkeys`, `Marks`, `Plugins`, `Permissions`, `Sync`, `Help`)
- `Esc`: Enter Vim Normal mode (or close Settings → clear query → hide launcher)

## Testing & CI

- **Unit & Integration Tests**: `just test-rust` and `just test-wasm` (including 100% bundled MDX help coverage in `cargo test -p spark help`)
- **FastNet-style BDD Suite**: `tests/bdd/` (Behave + Object-Oriented Drivers + per-scenario isolation)
  - Runs on **Linux (`ubuntu-24.04`)** on every PR & push to `main` (Xvfb + Vulkan Lavapipe + Draki DevTools MP4 recordings), and **daily** on **macOS** and **Windows**.
- **Releases & Differential Updates**: Automated via Release Please (`vX.Y.Z` tags + `Cargo.lock` sync) building macOS (`.dmg`, signed rsyncable `.app.tar.gz` + `.blockmap`), Linux (`.deb`, `.rpm`, `.AppImage` + `.blockmap`), Windows (`-setup.exe`, `.zip` + `.blockmap`), per-platform `update-manifest-{platform}.json`, and bundled WASM plugin archives with `.sha256` checksums.
