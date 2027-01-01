---
title: Keyboard Flow & Vim Leap
description: Navigate results, preview files, trigger Alt+1..5 actions, and leap rows in Vim Normal mode without touching the mouse.
---

Spark is built for zero-mouse execution. Both standard Spotlight/Emacs shortcuts
and an optional **Vim / Leap Mode** (enabled by default in Settings → General)
work seamlessly across macOS, Linux, and Windows.

## Global & Insert Mode Shortcuts

| Key                              | Behavior                                                                             |
| -------------------------------- | ------------------------------------------------------------------------------------ |
| `↑` / `↓` or `Ctrl+N` / `Ctrl+P` | Move selection and update the split preview live                                     |
| `Enter` / `Cmd+Enter`            | Execute primary action or enter a highlighted plugin trigger (`color`, `hash`, `rg`) |
| `Tab` / `→`                      | Autocomplete file path, drill into folder, or open lazy sub-list                     |
| `←`                              | Step up to parent directory or exit active trigger                                   |
| `Alt+1` … `Alt+5`                | Execute footer action slots 1–5 (Reveal, VS Code, Copy Path, Copy Name, Terminal)    |
| `Cmd+Y` (macOS)                  | Open native `QLPreviewPanel` Quick Look for the selected file                        |
| `Cmd+R` / `Ctrl+R`               | Reveal & select file in Finder / File Manager                                        |
| `Cmd+Shift+C`                    | Copy full path or primary payload                                                    |
| `Alt+Cmd+V` / `Ctrl+Shift+V`     | Summon directly into Clipboard & OCR History (`cb`)                                  |
| `Cmd+Shift+B` / `Alt+B`          | Add/remove selected file in the multi-file **File Buffer** (`buf`)                   |
| `Cmd+,` / `Ctrl+,`               | Open standalone Settings window                                                      |

## Vim / Leap Mode

Every summon starts in **Insert** mode so you can type immediately. Press `Esc`
(or `Ctrl+[`) to transition cleanly into **Normal** mode — the search input is
disabled so IME/keyboard input never leaks while leaping:

| Key (Normal Mode)     | Action                                                       |
| --------------------- | ------------------------------------------------------------ |
| `1` – `9`             | Leap directly to visible result row 1–9                      |
| `A` `S` `D` `F` `G`   | Trigger footer action slots 1–5 directly                     |
| `j` / `k` / `h` / `l` | Navigate rows or step in/out of folders                      |
| `0` / `Shift+G`       | Jump to first / last result                                  |
| `Ctrl+F` / `Ctrl+B`   | Page down / page up                                          |
| `Ctrl+O` / `Ctrl+I`   | Navigate jump list back / forward                            |
| `Space`               | Cycle inline OS control if present, otherwise toggle preview |
| `Shift+J` / `Shift+K` | Scroll the right-hand preview pane                           |
| `y`                   | Copy primary payload                                         |
| `Shift+/` (`?`)       | Open keyboard cheat sheet overlay                            |
| `i` or `/`            | Return to **Insert** mode and refocus search input           |
| `Esc` (in Normal)     | Hide the launcher window                                     |
