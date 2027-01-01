---
title: Context Providers
description: How Spark detects your active Finder selection, browser tab, terminal working directory, or code editor workspace before stealing focus.
---

Before Spark brings its launcher window to the front, `ContextProviderRegistry`
runs bounded, non-blocking probes against the foreground application and fans
the resulting `ActiveContext` out to every interested plugin.

## Supported Foreground Sources

| Context Source             | Mechanism                                                                                                                                      | What Flows Into Spark                                                                                    |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| **Finder & File Managers** | 300 ms bounded AppleScript (with child `KillOnDrop`) or `AXDocument` when Accessibility is already granted                                     | All selected files + active directory (`effective_dir`) — auto-scrolls file browser to the selected item |
| **Browsers (6 Supported)** | 350 ms bounded probe across running Chrome, Arc, Brave, Edge, Vivaldi, and Safari (never launches closed browsers)                             | Active tab title & URL — powers `tab`, `qr`, `clip`, Bitwarden (`bw`), and TOTP Vault (`otp`)            |
| **Terminals**              | `proc_pidinfo` (macOS) / `/proc/<pid>/cwd` (Linux: Ghostty, Kitty, Alacritty, WezTerm, GNOME Terminal, Konsole) + Terminal/iTerm tab detection | Live working directory — pins `rg` Live Grep root automatically                                          |
| **Editors**                | `AXDocument` workspace resolution (never triggers permission popups)                                                                           | Active project root — unlocks 1-click `Cargo.toml` (`crate`) and `package.json` (`npm`) updaters         |
| **Text Inputs**            | <= 80 ms focused-element check                                                                                                                 | Elevates Clipboard History (`cb`) and Snippets (`snip`) to top slots with zero upfront I/O               |

## Context Isolation

Switching from a browser to Finder, Terminal, or an editor immediately clears
the active browser tab context so stale URLs never leak into `qr`, `clip`, `bw`,
or `otp`.
