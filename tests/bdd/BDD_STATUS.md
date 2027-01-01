# Draki Spark BDD Tracker

Last updated: 2027-01-01

Latest run: macos run (16/16 passed)

Stable key: **feature path + scenario name** (line numbers omitted).

Legend: `[x]` passed · `[ ]` failing · `[?]` tagged, not run yet · `-` not
tagged for that platform

## Platform scenarios

| #  | Feature                                 | Scenario                                                                                        | linux | macos | windows |
| -- | --------------------------------------- | ----------------------------------------------------------------------------------------------- | ----- | ----- | ------- |
| 1  | `features/01_core_search.feature`       | App priority beats files and web triggers morph pills                                           | [?]   | [x]   | [?]     |
| 2  | `features/01_core_search.feature`       | Calculator evaluates arithmetic, units, and hex literals in real time                           | [?]   | [x]   | [?]     |
| 3  | `features/01_core_search.feature`       | Color, Hash, Case, Emoji, JWT, and QR render in-window previews                                 | [?]   | [x]   | [?]     |
| 4  | `features/02_files_and_grep.feature`    | Directory browsing, split preview, and file buffer staging                                      | [?]   | [x]   | [?]     |
| 5  | `features/02_files_and_grep.feature`    | Live Grep path pill, instant toggles, highlighted preview, and Tab ring                         | [?]   | [x]   | [?]     |
| 6  | `features/02_files_and_grep.feature`    | Clipboard history search displays seeded clips deterministically                                | [?]   | [x]   | [?]     |
| 7  | `features/03_vim_marks_drawer.feature`  | Vim Normal mode navigation, directory h/l drill-down, and right-pane leap                       | [?]   | [x]   | [?]     |
| 8  | `features/03_vim_marks_drawer.feature`  | Global single-letter marks pin, stacked query-bar chips, and apostrophe jump                    | [?]   | [x]   | [?]     |
| 9  | `features/03_vim_marks_drawer.feature`  | Action drawer opens via CmdOrCtrl+K with filtering and Vim navigation                           | [?]   | [x]   | [?]     |
| 10 | `features/04_plugins_mocked_io.feature` | DevOps plugins run deterministically against exec stubs                                         | [?]   | [x]   | [?]     |
| 11 | `features/04_plugins_mocked_io.feature` | Browser tabs, Web Clipper, Snippets, and Quicklinks work with fixtures                          | [?]   | [x]   | [?]     |
| 12 | `features/04_plugins_mocked_io.feature` | OS System live inline toggles and AX Window Switcher, Manager, and Menu Bar work cross-platform | [?]   | [x]   | [?]     |
| 13 | `features/04_plugins_mocked_io.feature` | Missing OS permission shows pre-flight guidance card before waking plugin                       | [?]   | [x]   | [?]     |
| 14 | `features/05_settings_and_sync.feature` | Borderless CSD Settings toggles theme, live bilingual i18n, and Vim mode                        | [?]   | [x]   | [?]     |
| 15 | `features/05_settings_and_sync.feature` | Settings manages Plugins, Permissions, Marks, Snippets, and Quicklinks                          | [?]   | [x]   | [?]     |
| 16 | `features/05_settings_and_sync.feature` | Settings WebDAV push and pull sync round-trips against local MockHttpServer                     | [?]   | [x]   | [?]     |

## Platform-neutral scenarios

| # | Feature | Scenario | Status |
| - | ------- | -------- | ------ |
