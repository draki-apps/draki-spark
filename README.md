# Spark

Fast, minimalist Spotlight-class desktop launcher for **macOS**, **Windows**, and **Linux (GNOME Wayland & X11)** built with [Draki](https://github.com/draki-apps/draki) and native **GPUI**. Search, ranking, and plugins stay GUI-free Rust; plugins are strictly **data-only**, asynchronous, and toggleable on demand — zero UI trees from plugins, zero work when disabled.

Licensed under GNU General Public License v2.0 (`GPL-2.0-only`). See [LICENSE](LICENSE).

## Highlights

- **Core Launcher Platform ("Base + 38 Toggleable WASM Plugins")**: Native app & system command indexing with Pinyin matching and persistent SQLite frecency (`frecency.sqlite`), files & 64-item File Buffer (`buf`), Global Single-Letter Marks (`mk` / `'`), Numbat calculator/unit conversion, web search, SQLite clipboard + OCR history, and 38 sandboxed `wasm32-wasip2` plugins — every plugin can be switched ON or OFF independently (`plugins_state.json`).
- **Cross-OS Keyboard Ergonomics & Internationalization**: Stacked layered context tool switching with `Tab` / `Shift+Tab`, `CmdOrCtrl+K` Action Drawer, `CmdOrCtrl+P` preview toggle, tiered `Esc`, and optional `vim_mode` with Normal/Insert navigation and Leap labels. UI strings live in external `locales/en.json` and `locales/zh-CN.json` catalogs, with System, English, and Simplified Chinese selection in **Settings → General**.
- **Quick AI**: BYOK streaming for OpenAI, Anthropic, Gemini, OpenRouter, OpenAI-compatible endpoints, and local Ollama, with configurable base URLs and models, OS-secret-store API keys, built-in commands (`fix`, `summarize`, `explain`, `translate`, `concise`), and custom prompt commands.
- **Zsh-Style Query History & Inline Ghost Autosuggestions**: Reverse fuzzy search overlay (`Ctrl+R` across macOS, Windows, and Linux in both Default and Vim modes: `Enter` execute, `Tab` fill-for-editing, `Backspace`/`Shift+Delete` remove entry, `Esc` draft restore), prefix-filtered / MRU cycling (`Alt+ArrowUp` / `Alt+ArrowDown`) preserving unsent drafts, inline ghost acceptance (`Ctrl+E` + clickable `⌃E`/`Ctrl+E` chip; `Alt+ArrowRight` / `Alt+F` next-word/CJK chunk), automatic secret & sensitive-trigger exclusion, and toggle + **Clear History** in **Settings → General**.
- **Floating Quick Notes (`/notes`) & WebDAV Auto-Sync**: Dedicated translucent GPUI glass `/notes` window alongside the `note` / `notes` / `memo` plugin, with collapsible sidebar (`CmdOrCtrl+\`), `#tag` filtering, Daily Note (`CmdOrCtrl+D`), Edit / Split / Preview modes with clickable Markdown `- [ ]` / `- [x]` checkboxes, 300ms auto-save, and portable `$CONFIG/notes/*.md` files. With WebDAV Notes Sync enabled, HTTPS Keychain ETag `If-Match` / `HTTP 412` 15-second debounced auto-sync creates non-destructive `.conflict-*.md` copies rather than overwriting divergent edits.
- **Performance & Security**: Tier-1 0ms local search (`p50 = 151 µs`, `p99 < 200 µs`, `0 B` net retained heap), zero-alloc history/calculator hot paths, and pure-Rust zero-fork macOS `.app` scanning.
- **3-OS Desktop Parity (macOS · Windows 10/11 · Linux GNOME)**:
  - **Apps & Icons**: Pure-Rust zero-fork macOS `.app` & System Settings scan; Windows Start Menu `.lnk`, `AppxManifest.xml` (`SystemApps` / `WindowsApps`), and `.exe` indexing with 64×64 Win32 Shell icons; Linux XDG, **Flatpak**, and **Snap** `.desktop` discovery with `Exec=` deduplication, `gsettings` icon themes, and `rsvg-convert` caching.
  - **Foreground Context & Paste**: Captures selections and working directories from Finder / File Explorer (`Shell.Application`) / GNOME Files (`org.freedesktop.FileManager1`) and active terminals (`proc_pidinfo` / Windows PEB CWD / Linux `/proc/<pid>/cwd` + `tmux`), plus direct paste restoration (`⌘V`, Win32 `SendInput` `Ctrl+V`, and `wtype` / `ydotool` / `xdotool`).
  - **Window & System Control**: 12-preset Window Management (`wm`) and Window Switcher (`win`) across macOS Accessibility, Win32 + DWM border compensation, GNOME Shell (`org.gnome.Shell.Extensions.Windows` / `Eval`), and X11 (`wmctrl` / `xdotool`), plus live inline OS toggles (`sys`).
  - **Secrets, Media & Browsers**: OS secret stores (macOS Keychain, Windows Credential Manager, GNOME Keyring / Secret Service), native eyedroppers & OCR (`NSColorSampler` + Vision, Win32 `GetPixel`/`BitBlt` + WinRT `Windows.Media.Ocr`, `xdg-desktop-portal` + `tesseract`), and live browser tabs via AppleScript, Chromium CDP (`--remote-debugging-port=9222` / `DevToolsActivePort`), and native Firefox `mozLz40` session stores.
- **Power-User File Workflows & Rich Split Preview**: Live `/` / `~` / `C:\` directory browsing with a stacked layered context tool switcher (`Tab` / `Shift+Tab`: `Files` → `rg` → manifest tools such as `crate` / `npm`), syntax-highlighted code (`syntect`), PDF/SVG/font/ZIP previews, rich split previews for non-file rows (clipboard, snippets, bookmarks, browser history, devtools, JWT/certificates, and AI results), multi-span Live Grep match highlighting, Quick Look (`Cmd+Y` on macOS), Windows `IShellItemImageFactory` thumbnails, Linux Freedesktop cache + `pdftoppm` / `rsvg-convert`, and **File Buffer (`buf`)** batch copy/move/zip/trash (Finder Trash, Windows Recycle Bin, `gio trash`).
- **Launch at Login (`draki-plugin-autostart`) & Differential Updates (`updater-plus 0.8.1`)**:
  - **Launch at Login**: Toggle in **Settings → General** to register `dev.draki.spark` with `--hidden` silent startup across macOS LaunchAgents, Windows Registry, and Linux XDG autostart (reconciled live on Settings open).
  - **Verified Differential Updates**: FastCDC `.blockmap` differential patching (`--changing-last`) against a bounded 1-archive verified baseline cache (`<cache_dir>/spark/updates/baseline/` or `$SPARK_CONFIG_DIR/updates/baseline/`), HTTPS GitHub release host pinning, SHA-256 + Ed25519 verification, and `codesign`-verified symlink-hardened atomic rollback swaps for `Spark.app` from `.app.tar.zst` on macOS.
- **Security, Sync & Sandboxing**: WebDAV passwords, GitHub PATs, and Quick AI provider keys are kept in the OS secret store and never echoed back to the UI; GitHub always uses HTTPS, and WebDAV/provider URLs enforce HTTPS by default (WebDAV plain HTTP requires an explicit opt-in and is limited to localhost or private LAN hosts). Wasmtime components use epoch interruption, memory caps, default-deny HTTPS domain allowlists with DNS SSRF validation, scoped filesystem/command capabilities, and bundled MDX help guides in **Settings → Help**.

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

### Bundled WASM Plugins (38)

Every plugin below is `wasm32-wasip2`, data-only, asynchronous, sandboxed, and individually toggleable.

| Trigger(s) | Plugin | Capability |
| --- | --- | --- |
| `ai` / `claude` / `grok` / `gemini` / `pplx` / `gpt` | AI Chat & Models | Quick AI streaming, model-scoped web fallbacks, and `@model` selection |
| `zip` | Archive & Compress | ZIP creation/extraction with optional passwords and archive safety guards |
| `bw` | Bitwarden | Search a Bitwarden vault and copy logins through the `bw` CLI |
| `bm` | Bookmarks | Search bookmarks from major Chromium browsers and Firefox |
| `hist` | Browser History | Search browser history from major Chromium browsers, Safari, and Firefox |
| `tab` | Browser Tabs | Search and switch live tabs across running browsers |
| `case` | Case Converter | Convert text among identifier case styles |
| `color` | Color Picker | Convert and preview HEX/RGB/HSL/OKLCH colors; native eyedropper |
| `dev` / `uuid` / `json` / `url` / `urld` / `epoch` / `unix` | Devtools | Offline UUID, encoding, hash, color, time, and JSON utilities |
| `dk` | Docker | Manage containers and images, shell exec, and quick-run commands |
| `proj` | Editor Projects | Open recent VS Code, Cursor, Windsurf, Zed, and JetBrains projects |
| `em` | Emoji | Search, paste, and copy Unicode emoji and symbols, including skin tones |
| `gh` | GitHub | Search repositories, issues, and pull requests with a Keychain-backed PAT |
| `hash` / `b64` | Hash & Base64 | Streaming file hashes, checksum verification, and Base64 encoding |
| `img` | Image Tools | Scan documents, convert/resize, strip EXIF, and export images to PDF |
| `jwt` / `cert` | JWT & Certificates | Decode JWT tokens and inspect X.509 certificates |
| `k8s` | Kubernetes | Switch contexts/namespaces, exec into pods, and port-forward |
| `kill` | Kill Process | Find and terminate running processes |
| `rg` | Live Grep | Ripgrep file-content search in the active directory with multi-span previews |
| `menu` | Menu Bar Search | Find and run commands in the frontmost macOS app menu |
| `ocr` | OCR & QR | Capture or recognize screen text and route QR codes |
| `sys` | System | Appearance, network, Bluetooth, audio, mic, media, Focus, desktop, and keep-awake controls |
| `pdf` | PDF Tools | Merge PDFs, extract text, and export pages as PNG |
| `crate` / `npm` | Package Registry | Search crates.io/npm and audit or update manifests |
| `port` | Port Killer | Inspect listening ports and terminate owning processes |
| `top` | Process Manager | Monitor CPU/RAM and manage running processes |
| `qr` | QR Code | Generate scannable QR codes from a browser URL or text |
| `note` / `notes` / `memo` | Quick Notes | Markdown scratchpad and `$CONFIG/notes` manager with tags and optional WebDAV sync |
| `ql` | Quicklinks | Open saved links, search templates, and paths |
| `snip` | Snippets | Expand saved snippets, dates, and tab-stop placeholders |
| `ssh` | SSH Connect | Search `~/.ssh/config` hosts and connect in a terminal |
| `ts` | Tailscale | Search tailnet peers and copy tailnet addresses |
| `tmux` | tmux | Use the focused pane's directory as context and jump to tmux panes |
| `otp` / `pw` / `ed25519` | TOTP Vault | Encrypted TOTP codes, passwords, and Ed25519 keys |
| `tr` | Translate | Translate between languages and look up dictionary definitions |
| `clip` | Web Clipper | Strip tracking parameters and clip browser tabs as Markdown |
| `wm` | Window Management | Snap, center, maximize, and move the frontmost window |
| `win` | Window Switcher | Jump to any open window by title or app name |

## Keyboard Shortcuts

- `↑` / `↓` (or Vim Normal `j` / `k`): Move selection and update the split preview live
- `1`–`9` (Vim Normal): Leap directly to a visible result
- `↩` / `CmdOrCtrl+↩`: Open / activate the selected row
- `→` / `CmdOrCtrl+→`: Preview the selected item or drill into a folder
- `←` / `CmdOrCtrl+←`: Step up to the parent folder, close the preview, or exit the active trigger
- `Tab` / `Shift+Tab`: Cycle the stacked layered context tool switcher or view modes in either direction
- `Ctrl+R`: Open reverse fuzzy query history search overlay (macOS, Windows, and Linux; Default & Vim modes; `↩` execute, `Tab` fill, `Backspace`/`Shift+Delete` remove, `Esc` draft restore)
- `Alt+ArrowUp` / `Alt+ArrowDown`: Cycle prefix-filtered / MRU query history preserving unsent draft
- `Ctrl+E`: Accept full inline ghost autosuggestion (clickable `⌃E` / `Ctrl+E` chip)
- `Alt+ArrowRight` / `Alt+F`: Accept next word or CJK chunk of ghost autosuggestion
- `CmdOrCtrl+K`: Toggle the Action Drawer
- `CmdOrCtrl+P`: Toggle the split preview
- `Cmd+Y` (macOS): Quick Look the selected file
- `Alt+1`–`5`: Run secondary footer actions 1–5
- `Cmd+R` (macOS) / `CmdOrCtrl+Shift+R` / `Shift+↩`: Reveal and select the item in Finder / File Explorer / GNOME Files
- `CmdOrCtrl+Shift+C`: Copy the path or primary text payload
- `CmdOrCtrl+Shift+B` / `Alt+B`: Stage/unstage a file or folder in the 64-item File Buffer (`buf`)
- `Alt+Cmd+V` (macOS) / `Ctrl+Shift+V` (Linux/Windows): Jump directly into Clipboard History
- `CmdOrCtrl+,`: Open Settings (`General`, `Hotkeys`, `Marks`, `Plugins`, `Permissions`, `Sync`, `Help`)
- `CmdOrCtrl+\` / `CmdOrCtrl+D` *(in `/notes`)*: Toggle the Quick Notes sidebar / open today's Daily Note
- `Esc`: Tiered dismissal — close overlays first, then preview, query/active trigger, and finally hide the launcher; optional `vim_mode` uses Normal/Insert states and enters Normal before hiding

## Testing & CI

- **Unit & Integration Tests**: `just test-rust` and `just test-wasm` (including 100% bundled MDX help coverage in `cargo test -p spark help`)
- **FastNet-style BDD Suite**: `tests/bdd/` (Behave + Object-Oriented Drivers + per-scenario isolation)
  - Runs on **Linux (`ubuntu-24.04`)** on every PR & push to `main` (Xvfb + Vulkan Lavapipe + Draki DevTools MP4 recordings), and **daily** on **macOS** and **Windows**.
- **Releases & Differential Updates**: Automated via Release Please (`vX.Y.Z` tags + `Cargo.lock` sync) building macOS (`.dmg`, signed `.app.tar.zst` + `.blockmap` with `--changing-last` and symlink-hardened atomic rollback), Linux (`.deb`, `.rpm`, `.AppImage` + `.blockmap`), Windows (`-setup.exe`, `.zip` + `.blockmap`), per-platform `update-manifest-{platform}.json`, and bundled WASM plugin archives with `.sha256` checksums.
