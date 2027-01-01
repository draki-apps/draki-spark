# Changelog

## [0.3.1](https://github.com/draki-apps/spark/compare/v0.3.0...v0.3.1) (2027-01-01)


### Features

* **settings:** add bundled MDX help guides for all plugins and core features ([cf52baa](https://github.com/draki-apps/spark/commit/cf52baabd8c7989675b902ec18455c54ebf91afb))
* **settings:** integrate draki-plugin-autostart and launch-at-login toggle ([586c29c](https://github.com/draki-apps/spark/commit/586c29ca2dbf88f72b7869482dbd1c0c43b7a322))


### Bug Fixes

* **ci:** skip rustfmt on generated modules and use pull_request for pr target check ([49e2fe6](https://github.com/draki-apps/spark/commit/49e2fe60ef6f6c5d4957fb16e3d6ce59dcc50d70))
* **fs,launcher:** skip unavailable optional scope dirs and preserve pin toast on config reload ([944d76b](https://github.com/draki-apps/spark/commit/944d76ba73ce9063d5cb41f47b8156f657d88d02))
* **launcher:** drop out-of-order search snapshots by generation and reconcile surface before composing grep query ([a10ab72](https://github.com/draki-apps/spark/commit/a10ab72f2932fe943cb02a9958b9d3be7d38450d))
* **release:** sign macOS app bundle and rebuild native hdiutil DMG ([2ed1d59](https://github.com/draki-apps/spark/commit/2ed1d5920ae1a9da96a466c17bf5d4d1edb6592e))

## [0.3.0](https://github.com/draki-apps/spark/compare/v0.2.0...v0.3.0) (2027-01-01)

### Features

- **marks:** add global single-letter marks (`marks.nvim` / Harpoon style) with
  stacked query-bar chips (`'a`..`'z`), Vim Normal `m`+`<a-z>` pinning and `'`
  jump list, `mk` trigger, Action Drawer pin/remove, and Settings -> Marks
  manager (closes #9)
- **plugins:** add pluggable context providers (`[provides.context]`) and
  bundled `tmux` plugin (37 bundled `wasm32-wasip2` plugins total)
- **ui:** upgrade to Draki `v0.2.3`, removing 1,100+ lines of custom
  scroll-observer and macOS ObjC FFI workarounds in favor of native
  `WindowBlurred`, `PreviewClosed`, `exclude_from_switcher`,
  `<ScrollArea scrollToIndex disabled>`, borderless CSD `windowDrag`, live
  runtime tray menu localization, container `fontFamily`, and native
  `flex-1 min-w-0 truncate`
- **testing:** add deterministic `SPARK_BDD_FIXTURE` I/O mock runtime and
  replace CLI shortcuts with a 3-OS recorded GPUI E2E BDD suite across 16
  scenarios

### Bug Fixes

- **windows:** support Windows disk prefixes (`C:\...`) in `spark-cap-fs`,
  drive-letter path browsing and Live Grep across host & WASM plugins, and
  reserve a 16 MiB MSVC main-thread stack in `build.rs`
- **launcher:** prevent long Live Grep path pills from overflowing the query bar
  and keep Settings Sync action buttons anchored above status text
- **plugin-host:** stop superseded queries from restarting WASM plugin compiles

## [0.2.0](https://github.com/draki-apps/spark/compare/v0.1.1...v0.2.0) (2027-01-01)

### Features

- **architecture:** migrate all 36 bundled plugins to sandboxed `wasm32-wasip2`
  (`draki:spark-plugin@0.2.0`) with capability-gated host crates
  (`spark-cap-fs`, `spark-cap-exec`, `spark-cap-secrets`, `spark-cap-browser`,
  `spark-cap-media`, `spark-cap-ax`, `spark-preview`) and retire
  `spark-plugins-builtin`
- **launcher:** add single-shell 4-slot surface with `Tab` / `Shift+Tab` mode &
  directory tool ring, inline Live Grep path pill and instant flag toggles
  (`Aa`, `\b`, `.*`, `.git`), in-window `⌘K` Action Drawer with full Vim
  Normal/Insert controls, and auto-opening Live Grep file preview with
  matched-line highlighting
- **launcher:** add deterministic priority-tier ranking, data-driven plugin
  trigger pills, conflict-free Leap badges across results, preview pane,
  toggles, and footer slots, and preempting global hotkey backend (`Ctrl+Space`
  / `Cmd+Space`)
- **permissions:** add OS permission pre-flight guidance cards and Settings ->
  Permissions panel with macOS privacy status probes and per-OS plugin
  enablement (`enabled_on`)
- **settings:** switch Settings to a borderless CSD window, localize the system
  tray menu and OS command names (`en` / `zh-CN`), and adopt desktop `mimalloc`
  allocator
- **release:** bundle pinned `ripgrep 16.0.0` and all 36 WASM plugins into
  macOS, Linux, and Windows release installers

### Bug Fixes

- **launcher:** eliminate query-bar icon-to-input gap, keep result rows
  single-line without wrapping, and keep QR previews inside the split preview
  pane
- **platform:** gate macOS-only helpers and default OS-restricted plugins
  cleanly for Linux and Windows builds

## [0.1.1](https://github.com/draki-apps/spark/compare/v0.1.0...v0.1.1) (2026-12-31)

### Features

- **assets:** add command-prism app icon and monochrome tray icon
  ([4668958](https://github.com/draki-apps/spark/commit/46689580f5c82d59fd21e7ce6b2506188e1bb037))
- **bitwarden:** boost active browser site logins via browser provider
  ([a2212b6](https://github.com/draki-apps/spark/commit/a2212b67298b8aa679f641cd6216a2f07180dce5))
- build Draki Spark Spotlight-class desktop launcher
  ([a022806](https://github.com/draki-apps/spark/commit/a022806dee2be5bc74cdf063e89d3cb80d021791))
- **color:** add native screen eyedropper with NSColorSampler
  ([5690d11](https://github.com/draki-apps/spark/commit/5690d11356e39da84a008554438abb2d45a9758a))
- **core:** add Alt+1..5 action icons, ItemControl model, and 11 live macOS
  controls
  ([e93fad6](https://github.com/draki-apps/spark/commit/e93fad649573b847fbc376bc2f8ed5bc22cf3066))
- **core:** add rich file preview with QuickLook, PDFKit, and zip
  ([31baf10](https://github.com/draki-apps/spark/commit/31baf1038f26afa05c5544959ccf1a4392950725))
- **core:** add unified file and directory context provider
  ([9035acd](https://github.com/draki-apps/spark/commit/9035acdc6734e4800d6ffe2dc745e046621e5e71))
- **core:** register context provider, hash, zip, top, and AppPreferences
  ([e6cbea0](https://github.com/draki-apps/spark/commit/e6cbea01aa402c84ed2dea8d1662fc8729918fa7))
- **i18n:** add English and Simplified Chinese @draki/i18n catalog
  ([b7422cb](https://github.com/draki-apps/spark/commit/b7422cbbb61a806d80d1dcf4be64d03352e34be3))
- **ocr:** add cross-platform OCR, clipboard PNG, and screen region capture
  ([a7a2d6d](https://github.com/draki-apps/spark/commit/a7a2d6d47453d483fc79a3aef7aefd3c45b1568e))
- **plugins:** add browser clean URL and Markdown web clipper plugin
  ([f2a1445](https://github.com/draki-apps/spark/commit/f2a144565654165ab1c914aa701ff7361a610844))
- **plugins:** add browser tab provider and live open tabs switcher
  ([a4ba8a7](https://github.com/draki-apps/spark/commit/a4ba8a7c538e7cfa6383c87939720ee3bc4e370c))
- **plugins:** add context-aware zip compression and extraction
  ([b39299a](https://github.com/draki-apps/spark/commit/b39299aa3fe6f47bc8e6334d6d9dc80cf2320d2a))
- **plugins:** add crates.io and npm registry search and manifest updater
  ([9898a2a](https://github.com/draki-apps/spark/commit/9898a2aebfbf9410c27481909adeb8988dd29c36))
- **plugins:** add cross-platform PDF merge, OCR text, and PNG export plugin
  ([12fd523](https://github.com/draki-apps/spark/commit/12fd523ee7b91b4ae5b32da19ef968a038e96d1e))
- **plugins:** add cross-platform port killer plugin
  ([1dbd146](https://github.com/draki-apps/spark/commit/1dbd1462fb036e14fbf4bdcc4152d84f802e20f1))
- **plugins:** add crown streaming hash and base64 plugin with dwell tiers
  ([1767037](https://github.com/draki-apps/spark/commit/17670373d4657ca907efc57b8878432ceb19726b))
- **plugins:** add Docker and Podman container and image manager
  ([ccafdd9](https://github.com/draki-apps/spark/commit/ccafdd95703ca64d1cafc74080fdbf31569ebcad))
- **plugins:** add document scanner, image converter, and images-to-PDF plugin
  ([fad0fc8](https://github.com/draki-apps/spark/commit/fad0fc813649f72f0027c9a7b082866ec3e494f9))
- **plugins:** add encrypted TOTP 2FA vault, password, and Ed25519 plugin
  ([4d55888](https://github.com/draki-apps/spark/commit/4d55888b6ba03b2532103bf8dae40737d0bd7972))
- **plugins:** add JWT decoder and X.509 certificate inspector plugin
  ([394f1b3](https://github.com/draki-apps/spark/commit/394f1b3d20e293ebef38c008531e610e0c248423))
- **plugins:** add Kubernetes context, namespace, pod, and port-forward plugin
  ([8662d05](https://github.com/draki-apps/spark/commit/8662d05044f35ce318252142ca2c006e5506a295))
- **plugins:** add QR code generator with active browser URL sync
  ([f8df9d3](https://github.com/draki-apps/spark/commit/f8df9d3e48ed8d3276b6d1c1405ad8f917f722fd))
- **plugins:** add screen OCR and pure-Rust QR scanner plugin
  ([264a9bc](https://github.com/draki-apps/spark/commit/264a9bcba2c3119902bad2413e3e876da1187853))
- **plugins:** add snippet placeholder engine and Linux/Windows support
  ([602b9f6](https://github.com/draki-apps/spark/commit/602b9f6c42275c044f6b1aab1ba15305b9dbf224))
- **plugins:** add SSH config quick connect plugin
  ([27adfda](https://github.com/draki-apps/spark/commit/27adfda51c23e2b88a6c4d3acbe5d6bd0f94f19d))
- **plugins:** add top process manager with CPU and memory views
  ([b753388](https://github.com/draki-apps/spark/commit/b7533887c5822f1601654d2cf7d2029f85f97850))
- **plugins:** register all 13 new builtin plugins and browser/context fan-out
  ([04d15ac](https://github.com/draki-apps/spark/commit/04d15ac984e6e925a6062dadccbc7e7ca5e68c26))
- **preview:** add cross-platform font specimen, Office/EPUB, and bomb guards
  ([4cab28e](https://github.com/draki-apps/spark/commit/4cab28e5c7c1a5c9eafa7ae2fa341a42b14a4f88))
- **settings:** add standalone Settings window, WebDAV sync, updater, and i18n
  ([1eb5ba9](https://github.com/draki-apps/spark/commit/1eb5ba941a8b8461e83d3821c111f243e8e71383))
- **snippets:** add VS Code and Neovim JSONC snippets importer
  ([25ec0cb](https://github.com/draki-apps/spark/commit/25ec0cb8dd598710f9bfc76a69901299a91902ec))
- **ui:** add Vim/Leap mode, viewport 1-9 jump, A-G actions, and Emacs keys
  ([714d2a4](https://github.com/draki-apps/spark/commit/714d2a4aca26aba43f4cd5be0e1ab838e13f64ea))
- **ui:** upgrade to Draki 0.2.2, add Alt+1..5 icons, inline live controls, and
  updater
  ([b488893](https://github.com/draki-apps/spark/commit/b488893184e16d5f4c125cb09d37fe632c3c506a))
- **ui:** wire browser-provider summon and 14 new plugin trigger pills
  ([b26fa12](https://github.com/draki-apps/spark/commit/b26fa12163131492e0da54061abfe307919eece4))
- **ui:** wire ContextProvider summon, hash/zip/top pills, and snippet fill
  sheet
  ([9dcd419](https://github.com/draki-apps/spark/commit/9dcd4193008dcff0c56713d8c5032db545d2d4de))
- **ui:** wire rich preview, Quick Look Cmd+Y, and Vim Normal blur fix
  ([ee27bbe](https://github.com/draki-apps/spark/commit/ee27bbea72eb012318545e5007260f89bc210186))
- **webdav:** allow encrypted TOTP vault sync with private file mode
  ([260b9fe](https://github.com/draki-apps/spark/commit/260b9febe82bffc1040b03efbde9c7e8c745533c))

### Bug Fixes

- **archive:** guard ZIP extraction against ZIP bombs and Zip-Slip
  ([3456bb4](https://github.com/draki-apps/spark/commit/3456bb4e92fb9ed17e8d4e4646908d49e4d24247))
- **bdd:** clear active trigger before retyping and route Settings clicks by
  page node_id
  ([85a35ca](https://github.com/draki-apps/spark/commit/85a35ca8bbd89719274e60cc29f3a7cafc52a523))
- **ci:** remove deleted patch-draki-image-handle step from setup-node-pnpm
  ([7ebe77c](https://github.com/draki-apps/spark/commit/7ebe77c542cbec312629ebcb16ac1c007e1b9184))
- **ci:** resolve Linux clippy cfg gates, clipboard poll check, and BDD runner
  script
  ([a5c139f](https://github.com/draki-apps/spark/commit/a5c139f2d217e2fd0b7e07e003ba20de556c8cb8))
- **ci:** use bash for wasm just recipes and simplify non-macos focus probe
  ([17f17b2](https://github.com/draki-apps/spark/commit/17f17b2acd1f9d735d5b8b218151534d70170cff))
- **host:** finalize macOS dispatch queue link, FileBuffer, and plugin tests
  ([f30f536](https://github.com/draki-apps/spark/commit/f30f536bb6de6a32e12ed8e1457e5828ae496829))
- **host:** verify updater releases, reload WebDAV pulls, and fix BDD
  multi-window targeting
  ([f50c2af](https://github.com/draki-apps/spark/commit/f50c2af2ca736c4cbd56b97589e0e33d374cc864))
- **linux:** restore X11 keyboard focus, DevTools text tracking, and Linux
  clippy
  ([24ca423](https://github.com/draki-apps/spark/commit/24ca423d7d02ffdfc4e9d66ff41bf1313fd674c9))
- **plugins:** enter plugin on Enter and parse CSS, 0x, and bare hex colors
  ([37defc2](https://github.com/draki-apps/spark/commit/37defc2c7ecf2dfbad7657260318adba7f8743b2))
- **security:** harden Touch ID, QuickLook, SSRF, Zip-Slip, and secret storage
  ([30fe12e](https://github.com/draki-apps/spark/commit/30fe12e2174c2be7316befb2bef352b0d59a8420))
- **settings:** bound plugin row text width so ON/OFF toggles stay inside the
  760px window
  ([de6cb06](https://github.com/draki-apps/spark/commit/de6cb06c60dd264fa694bc7322a815baa75922c6))
- **tray:** use TrayIconData::from_rgba for embedded tray icon
  ([19a8a89](https://github.com/draki-apps/spark/commit/19a8a8929a4514d1ff5a04725bc96ad7bd817f38))
- **ui:** restore full-width query input, gate macOS onboarding, and fix Linux
  clippy
  ([11e9ad3](https://github.com/draki-apps/spark/commit/11e9ad3246129ae931774eddd3ddb04c425e2d97))
- **ui:** scroll results viewport to off-screen selected item
  ([ab605b1](https://github.com/draki-apps/spark/commit/ab605b1147c113f20c25d731c98a2a68235a3f08))
