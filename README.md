# Spark

Fast, minimalist Spotlight-class desktop launcher built with [Draki](https://github.com/draki-apps/draki) and native **GPUI**. Search, ranking, and plugins stay GUI-free Rust; plugins are strictly **data-only**, asynchronous, and toggleable on demand — zero UI trees from plugins, zero work when disabled.

Licensed under GNU General Public License v2.0 (`GPL-2.0-only`). See [LICENSE](LICENSE).

## Highlights

- **Core Launcher Platform ("Base + Toggleable Plugins")**: Apps, system settings, files, Numbat calculator/unit conversion, web search, clipboard history, built-in OS/CLI integrations, and sandboxed WebAssembly plugins — every capability can be switched ON or OFF independently (`plugins_state.json`).
- **Alfred-Style Animated Logo Pills (`@draki/motion`)**: Type `gg` (Google), `ddg` (DuckDuckGo), `gh` (GitHub), `gpt` / `grok` / `claude` / `gemini` (AI Chat), `em` (Emoji), `dev` (DevTools), `tr` (Translate), `cb` (Clipboard), or `/` / `~` (Files) and watch the search slot spring-morph into the branded pill.
- **Power-User File Workflows & Syntax-Highlighted Split Preview**: Live `/` and `~` directory browsing with `Tab` completion, interactive split preview pane (browse child folders/files or view syntax-highlighted source files via `syntect`), full-path preview strip, instant **Reveal & Select in Finder** (`⌘R`), and **Copy Path** (`⇧⌘C`).
- **Liquid Glass Chrome & 3-Tab Settings Dialog**: Glassmorphic launcher shell (`<GpuiGlass>`), spring-animated logo pills, and a dedicated modal Settings dialog (`General` / `Hotkeys` / `Plugins`) separated cleanly from first-run hotkey onboarding.
- **Smart Clipboard & Lazy Sub-List Drill-Down**:
  1. Dedicated Windows `Win+V`-style global plugin hotkey (`Alt+Cmd+V` on macOS, `Ctrl+Shift+V` on Linux/Windows) jumps straight into Clipboard History (`cb `).
  2. Context-aware summon detection (`<= 80ms` timeout): if summoned while focused inside a text input, `Clipboard History → Paste` rises to Row #1 and `Snippets →` to Row #2 with zero upfront I/O.
  3. Press `→` / `⌘→` / `Tab` / `Enter` to lazily query that single sub-list asynchronously; `←` / `Esc` returns.
- **macOS `Cmd+Space` Choice**: On first launch, choose to replace Spotlight (with guided Keyboard Settings OR explicit user-confirmed disable + 1-click restore) or keep Spotlight and bind `Alt+Space`, `Ctrl+Space`, or `Cmd+Shift+Space`.
- **Sandboxed Async Data-Only WASM Plugins (`wasm32-wasip2`)**: Wasmtime component model with epoch interruption, 32–64 MiB memory cap, default-deny HTTPS domain allowlist, SSRF IP blocklist, and per-plugin KV storage.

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

## Triggers & Plugins

| Trigger | Plugin | Runtime | Notes |
| --- | --- | --- | --- |
| *(plain text)* | Apps, Files, Calc, System | Core | Fuzzy ranking + keyword latching + Numbat math/units |
| `gg` / `ddg` / `wiki` / `yt` | Web Search | Core | Animated logo pills + fallback web search |
| `cb` / `Alt+Cmd+V` (`Ctrl+Shift+V`) | Clipboard History | Core | Local WAL SQLite, password-manager exclusion, pinning |
| `/` / `~` / `f <name>` | File Browser & Search | Core | Tab completion, `⌘R` reveal in Finder, `⇧⌘C` copy path |
| `gpt` / `ai` / `grok` / `claude` / `gemini` / `pplx` | AI Chat & Models | WASM | Start new session with `@model` pinning & saved default |
| `gh` | GitHub | WASM | Live repos/issues search, `owner/repo` jump, clone action |
| `em` | Emoji & Symbols | WASM | Bilingual English + Chinese search, copy glyph / codepoint |
| `dev` | Developer Toolkit | WASM | Offline `uuid`, `b64`, `url`, `sha256`, `color`, `ts`, `json` |
| `tr` | Quick Translate | WASM | Auto `en↔zh-CN` / `en:ja` translation + dictionary |
| `sys` (or `dark` / `light` / `wall`) | OS System & Settings | Builtin | Dark/Light mode, wallpaper switcher, OS settings panes |
| `bm` | Browser Bookmarks | Builtin | Chrome, Arc, Brave, Edge, Vivaldi, Safari, Firefox |
| `bw` | Bitwarden | Builtin | Vault search via `bw` CLI (secrets copied only on action) |
| `ts` | Tailscale | Builtin | Nodes, IPs, SSH, exit nodes via `tailscale status --json` |
| `kill` | Kill Process | Builtin | Search processes, SIGTERM / SIGKILL |
| `snip` | Snippets | Builtin | Dynamic `{{date}}`, `{{time}}`, `{{uuid}}`, `{{clipboard}}` |
| `code` | Editor Projects | Builtin | Recent VS Code, Cursor & Zed workspaces |

## Keyboard Shortcuts

- `↑` / `↓`: Move selection (and update file/folder split preview live)
- `↵` / `⌘↵`: Open / activate selected row
- `→` / `⌘→` / `Tab`: Preview selected file or folder, drill into previewed folder / lazy sub-list (`Clipboard History →`, `Snippets →`, `AI Chat →`), or autocomplete
- `←` / `⌘←`: Step up to parent folder, close preview, or exit active trigger
- `⌘R`: Reveal and select file in Finder / File Manager
- `⇧⌘C`: Copy full path (or preview text)
- `Alt+Cmd+V` (macOS) / `Ctrl+Shift+V` (Linux/Windows): Jump directly into Clipboard History
- `⌘,`: Toggle Settings & per-plugin switches
- `Esc`: Close Settings → clear query → hide launcher

## Testing & CI

- **Unit & Integration Tests**: `just test-rust` and `just test-wasm`
- **FastNet-style BDD Suite**: `tests/bdd/` (Behave + Object-Oriented Drivers + per-scenario isolation + `tests/bdd/BDD_STATUS.md`)
  - Runs on **Linux (`ubuntu-24.04`)** on every PR & push to `main`, with Xvfb + Vulkan Lavapipe + Draki DevTools MP4 screen recording uploaded to GitHub Actions Artifacts (`review.html`, `.mp4` videos, logs, traces).
  - Runs **daily** on **macOS** and **Windows** (`schedule: cron`), also uploading screen recordings to Artifacts.
- **Releases**: Automated via Release Please (`vX.Y.Z` tags + `Cargo.lock` version sync) building macOS (`.dmg`, `.app.tar.gz`), Linux (`.deb`, `.rpm`, `.AppImage`), Windows (`.zip`, `-setup.exe`), and bundled WASM plugins tarballs with `.sha256` checksums.
