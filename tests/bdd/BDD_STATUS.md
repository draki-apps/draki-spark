# Draki Spark BDD Tracker

Last updated: 2026-12-31

Latest run: macos run (6/6 passed)

Stable key: **feature path + scenario name** (line numbers omitted).

Legend: `[x]` passed · `[ ]` failing · `[?]` tagged, not run yet · `-` not
tagged for that platform

## Platform scenarios

| # | Feature                            | Scenario                                                 | linux | macos | windows |
| - | ---------------------------------- | -------------------------------------------------------- | ----- | ----- | ------- |
| 1 | `features/05_gui_launcher.feature` | Launcher morphs the Google and DuckDuckGo pills          | [?]   | [?]   | [?]     |
| 2 | `features/05_gui_launcher.feature` | Launcher switches to AI chat and file browsing           | [?]   | [?]   | [?]     |
| 3 | `features/05_gui_launcher.feature` | Launcher settings toggles theme and a plugin then closes | [?]   | [?]   | [?]     |

## Platform-neutral scenarios

| #  | Feature                                   | Scenario                                                                                                | Status |
| -- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------- | ------ |
| 4  | `features/01_core_search.feature`         | Google and DuckDuckGo triggers percent-encode the query                                                 | [x]    |
| 5  | `features/01_core_search.feature`         | Numbat evaluates arithmetic, unit conversion, and hex and binary literals                               | [x]    |
| 6  | `features/01_core_search.feature`         | Unmatched text falls back to web search                                                                 | [x]    |
| 7  | `features/01_core_search.feature`         | Disabling web search or the calculator removes their results                                            | [x]    |
| 8  | `features/02_files_and_clipboard.feature` | Live path browsing lists directories first with tab autocomplete and path actions                       | [x]    |
| 9  | `features/02_files_and_clipboard.feature` | Previewing a folder lists child entries and previewing a code file produces syntax-highlighted markdown | [x]    |
| 10 | `features/02_files_and_clipboard.feature` | Clipboard history records, deduplicates, and searches through cb                                        | [x]    |
| 11 | `features/02_files_and_clipboard.feature` | Clipboard skips blank clips and password managers                                                       | [x]    |
| 12 | `features/02_files_and_clipboard.feature` | Pinning a clip sorts it first even after newer clips                                                    | [x]    |
| 13 | `features/03_plugins_and_wasm.feature`    | AI model pinning persists the default model across commands                                             | [x]    |
| 14 | `features/03_plugins_and_wasm.feature`    | GitHub repo jump exposes the clone command                                                              | [x]    |
| 15 | `features/03_plugins_and_wasm.feature`    | Emoji, DevTools, and Translate components answer their triggers                                         | [x]    |
| 16 | `features/03_plugins_and_wasm.feature`    | OS appearance search and snippet placeholder expansion                                                  | [x]    |
| 17 | `features/03_plugins_and_wasm.feature`    | Disabling a WASM or builtin plugin removes it and does no work                                          | [x]    |
| 18 | `features/04_context_and_hotkeys.feature` | Default hotkey is Alt+Space and the clipboard hotkey is enabled                                         | [x]    |
| 19 | `features/04_context_and_hotkeys.feature` | Custom hotkey and plugin hotkey changes persist across commands                                         | [x]    |
| 20 | `features/04_context_and_hotkeys.feature` | Focused empty state promotes clipboard and snippets with no snippet I/O                                 | [x]    |
| 21 | `features/04_context_and_hotkeys.feature` | Unfocused empty state leads with AI, web search, and file browsing                                      | [x]    |
| 22 | `features/04_context_and_hotkeys.feature` | Activation latching boosts a repeated emoji choice                                                      | [x]    |
| 23 | `features/04_context_and_hotkeys.feature` | Spotlight plist parsing reports conflicts without touching macOS settings                               | [x]    |
