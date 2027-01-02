---
title: Keyboard Flow & Vim Leap
description: Cycle the Stacked Context Switcher via Tab ⇄, navigate results, pin single-letter Marks, trigger Alt+1..5 actions, and leap rows in Vim Normal mode.
---

Spark is built for zero-mouse execution. Both standard Spotlight/Emacs shortcuts
and **Vim / Leap Mode** (enabled by default in **Settings → General**) work
seamlessly across macOS, Windows, and Linux (GNOME).

## Stacked Layered Context Switcher (`Tab ⇄`)

Whenever two or more sibling tools participate in the active context ring (for
example `Files` ⇄ `Live Grep` ⇄ `Crates` ⇄ `Archive`, or Quick Notes `#tag`
filters), Spark renders an explicit **layered deck pill switcher** directly
under the query bar with peek-out card layers behind the active tool and a
clickable **`Tab ⇄`** keycap chip. Press `Tab` / `Shift+Tab` (or click any
sibling pill) to cycle tools in place without losing your active directory or
foreground context.

## Global & Insert Mode Shortcuts

| Key                              | Behavior                                                                                                                            |
| -------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `↑` / `↓` or `Ctrl+N` / `Ctrl+P` | Move selection and update the split preview live                                                                                    |
| `Enter` / `Cmd+Enter`            | Execute primary action or paste directly into the pre-summon frontmost window (`⌘V` / Win32 `SendInput` / `wtype` / `xdotool`)      |
| `Tab` / `Shift+Tab`              | Cycle the Stacked Layered Context Switcher (`Files` ⇄ `rg` ⇄ `crate` ⇄ `note`), autocomplete path, or switch plugin view modes      |
| `→` / `←`                        | Open split preview / drill into folder, or step up to parent directory / exit active trigger                                        |
| `Alt+1` … `Alt+5`                | Execute footer action slots 1–5 (Reveal, VS Code, Copy Path, Copy Name, Terminal)                                                   |
| `Cmd+K`                          | Toggle the Action Drawer (including **Pin to Mark**)                                                                                |
| `Ctrl+R` (history)               | Open Zsh-style fuzzy query history drawer (automatic secret exclusion)                                                              |
| `Alt+↑` / `Alt+↓`                | Cycle query history entries sharing the current prefix                                                                              |
| `Ctrl+E` / `Alt+→`               | Accept inline ghost completion suggestion in place                                                                                  |
| `CmdOrCtrl+D` (in `/notes`)      | Open or create today's Daily Note inside the floating Quick Notes window                                                            |
| `Cmd+Y` (macOS)                  | Open native `QLPreviewPanel` Quick Look for the selected file                                                                       |
| `Cmd+R` / `Ctrl+R`               | Reveal & select item in Finder, `explorer.exe /select,`, or `org.freedesktop.FileManager1.ShowItems`                                |
| `Cmd+Shift+C`                    | Copy full path or primary payload                                                                                                   |
| `Alt+Cmd+V` / `Ctrl+Shift+V`     | Summon directly into Clipboard & OCR History (`cb`)                                                                                 |
| `Cmd+Shift+B` / `Alt+B`          | Add/remove selected file or folder in the 64-item **File Buffer** (`buf`)                                                           |
| `Cmd+,` / `Ctrl+,`               | Open standalone Settings window (`General`, `Hotkeys`, `Plugins`, `Permissions`, `Snippets`, `Quicklinks`, `Marks`, `Sync`, `Help`) |

## Vim / Leap Mode

Every summon starts in **Insert** mode so you can type immediately. Press `Esc`
(or `Ctrl+[`) to transition cleanly into **Normal** mode — the search input is
disabled so IME/keyboard input never leaks while leaping:

| Key (Normal Mode)     | Action                                                                   |
| --------------------- | ------------------------------------------------------------------------ |
| `1` – `9`             | Leap directly to visible result row 1–9                                  |
| `A` `S` `D` `F` `G`   | Trigger footer action slots 1–5 directly                                 |
| `T U O P Z X C V B N` | Leap into items 1–10 in the right-hand directory preview pane            |
| `m` + `a–z`           | Pin selected folder, file, app, or URL to a **Global Mark** (`'a`–`'z`)  |
| `'` + `a–z`           | Jump straight to a pinned **Global Mark** from anywhere in Spark         |
| `j` / `k` / `h` / `l` | Navigate rows or step in/out of folders                                  |
| `0` / `Shift+G`       | Jump to first / last result                                              |
| `Ctrl+F` / `Ctrl+B`   | Page down / page up (8 rows)                                             |
| `Ctrl+O` / `Ctrl+I`   | Navigate jump list back / forward (up to 32 entries)                     |
| `Space`               | Toggle/cycle inline OS control if present, otherwise toggle preview pane |
| `Shift+J` / `Shift+K` | Scroll the right-hand preview pane                                       |
| `y`                   | Smart yank (path, URL, calculator answer, or snippet/clip text)          |
| `Q` `W` `E` `R`       | Toggle Live Grep (`rg`) flags (`Aa`, `\b`, `.*`, `.git`)                 |
| `Shift+/` (`?`)       | Open keyboard cheat sheet overlay                                        |
| `i` or `/`            | Return to **Insert** mode and refocus search input                       |
| `Esc` (in Normal)     | Hide the launcher window                                                 |
