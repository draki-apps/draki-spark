---
title: Context Providers
description: How Spark detects your active file manager selection, live browser tab, terminal working directory, or code editor workspace across macOS, Windows, and Linux.
---

Before Spark brings its launcher window to the front, `ContextProviderRegistry`
captures the pre-summon window and runs bounded, non-blocking probes against the
foreground application—fanning the resulting `ActiveContext` out to every
interested plugin.

## Supported Foreground Sources

| Context Source                      | Platform Mechanisms                                                                                                                                                                                                                                                          | What Flows Into Spark                                                                                   |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| **Finder, Explorer & GNOME Files**  | **macOS**: 300 ms AppleScript or `AXDocument`<br />**Windows**: `Shell.Application` COM active HWND selection & folder<br />**Linux (GNOME)**: `org.freedesktop.FileManager1` `OpenLocations`, `gio info` GVFS & Nautilus title                                              | Selected files + active directory (`effective_dir`) — powers `zip`, `img`, `pdf`, `ocr`, `hash`, `buf`  |
| **Live Browsers (7 Supported)**     | **macOS**: AppleScript across Chrome, Arc, Brave, Edge, Vivaldi & Safari<br />**Windows & Linux**: Loopback Chromium CDP (`127.0.0.1:9222` / `DevToolsActivePort`, 300 ms cap) + native Firefox `mozLz40` session reader                                                     | Active tab title & URL — powers `tab`, `qr`, `clip`, Bitwarden (`bw`), and TOTP Vault (`otp`)           |
| **Terminals & `tmux`**              | **macOS**: `proc_pidinfo` + Terminal/iTerm tab & `tmux` pane probe<br />**Windows**: Child-shell PEB `CurrentDirectory` (`NtQueryInformationProcess` / `ReadProcessMemory`) + window-title fallback<br />**Linux**: `/proc/<pid>/cwd` foreground process-group walk + `tmux` | Live working directory — pins `rg` Live Grep and `crate` / `npm` manifest inspection automatically      |
| **Code Editors**                    | Workspace resolution across VS Code, Cursor, Windsurf, Zed, and JetBrains IDEs                                                                                                                                                                                               | Active project root — unlocks 1-click `Cargo.toml` (`crate`) and `package.json` (`npm`) dependency sync |
| **Text Inputs & Focus Restoration** | `<= 80 ms` editable-focus check + pre-summon window restoration (`⌘V` on macOS, Win32 `SendInput` `Ctrl+V` on Windows, `wtype` / `ydotool` / `xdotool` on Linux)                                                                                                             | Promotes Clipboard History (`cb`) & Snippets (`snip`) to top rows and pastes directly on `Enter`        |

## Context Isolation

Switching from a browser to Finder / Explorer / GNOME Files, a terminal, or an
editor immediately clears the active browser tab context so stale URLs never
leak into `qr`, `clip`, `bw`, or `otp`.
