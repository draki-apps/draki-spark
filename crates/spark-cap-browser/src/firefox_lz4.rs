//! Native Firefox open-tab discovery via Mozilla `mozLz40\0` (`recovery.jsonlz4` / `previous.jsonlz4`).
//!
//! Decompresses Mozilla's 12-byte header + raw LZ4 block stream in 100% safe, zero-dependency Rust
//! with strict compressed/decompressed memory caps, then extracts open windows & tabs from the
//! Firefox `sessionstore` JSON snapshot without needing any browser extension.

#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

use crate::catalog::{ActiveBrowserTab, BrowserTab};
use crate::parse::usable_page_url;

pub(crate) const MOZLZ4_MAGIC: &[u8; 8] = b"mozLz40\0";
pub(crate) const MAX_MOZLZ4_COMPRESSED_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_MOZLZ4_DECOMPRESSED_BYTES: usize = 32 * 1024 * 1024;

const FIREFOX_ID: &str = "firefox";
const FIREFOX_NAME: &str = "Firefox";
const FIREFOX_BUNDLE_ID: &str = "org.mozilla.firefox";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MozLz4Error {
    TooShort,
    InvalidMagic,
    OutputTooLarge { declared: usize, limit: usize },
    TruncatedInput,
    InvalidOffset,
    OutputOverflow,
    LengthMismatch { expected: usize, actual: usize },
}

/// Decompresses a Mozilla `mozLz40\0` buffer using the default 32 MiB output cap.
pub(crate) fn decompress_mozlz4(input: &[u8]) -> Result<Vec<u8>, MozLz4Error> {
    decompress_mozlz4_with_limit(input, MAX_MOZLZ4_DECOMPRESSED_BYTES)
}

/// Pure-Rust, zero-`unsafe` Mozilla `mozLz40\0` (8-byte magic + LE `u32` size + LZ4 block) decoder.
pub(crate) fn decompress_mozlz4_with_limit(
    input: &[u8],
    max_output: usize,
) -> Result<Vec<u8>, MozLz4Error> {
    if input.len() < 12 {
        return Err(MozLz4Error::TooShort);
    }
    if &input[..8] != MOZLZ4_MAGIC {
        return Err(MozLz4Error::InvalidMagic);
    }
    let expected_u32 = u32::from_le_bytes([input[8], input[9], input[10], input[11]]);
    let expected = usize::try_from(expected_u32).map_err(|_| MozLz4Error::OutputTooLarge {
        declared: usize::MAX,
        limit: max_output,
    })?;
    if expected > max_output {
        return Err(MozLz4Error::OutputTooLarge {
            declared: expected,
            limit: max_output,
        });
    }
    let src = &input[12..];
    if expected == 0 {
        return if src.is_empty() {
            Ok(Vec::new())
        } else {
            Err(MozLz4Error::LengthMismatch {
                expected: 0,
                actual: src.len(),
            })
        };
    }

    let mut out = Vec::with_capacity(expected.min(64 * 1024));
    let mut pos = 0usize;
    while pos < src.len() {
        let token = src[pos];
        pos += 1;

        let mut lit_len = usize::from(token >> 4);
        if lit_len == 15 {
            loop {
                let extra = usize::from(*src.get(pos).ok_or(MozLz4Error::TruncatedInput)?);
                pos += 1;
                lit_len = lit_len
                    .checked_add(extra)
                    .ok_or(MozLz4Error::OutputOverflow)?;
                if extra != 255 {
                    break;
                }
            }
        }
        let lit_end = pos
            .checked_add(lit_len)
            .ok_or(MozLz4Error::TruncatedInput)?;
        if lit_end > src.len() {
            return Err(MozLz4Error::TruncatedInput);
        }
        if out
            .len()
            .checked_add(lit_len)
            .ok_or(MozLz4Error::OutputOverflow)?
            > expected
        {
            return Err(MozLz4Error::OutputOverflow);
        }
        out.extend_from_slice(&src[pos..lit_end]);
        pos = lit_end;

        // LZ4 block rule: the final sequence terminates immediately after its literals.
        if pos == src.len() {
            break;
        }

        let lo = *src.get(pos).ok_or(MozLz4Error::TruncatedInput)?;
        let hi = *src.get(pos + 1).ok_or(MozLz4Error::TruncatedInput)?;
        pos += 2;
        let offset = usize::from(u16::from_le_bytes([lo, hi]));
        if offset == 0 || offset > out.len() {
            return Err(MozLz4Error::InvalidOffset);
        }

        let mut match_len = usize::from(token & 0x0f) + 4;
        if (token & 0x0f) == 15 {
            loop {
                let extra = usize::from(*src.get(pos).ok_or(MozLz4Error::TruncatedInput)?);
                pos += 1;
                match_len = match_len
                    .checked_add(extra)
                    .ok_or(MozLz4Error::OutputOverflow)?;
                if extra != 255 {
                    break;
                }
            }
        }
        if out
            .len()
            .checked_add(match_len)
            .ok_or(MozLz4Error::OutputOverflow)?
            > expected
        {
            return Err(MozLz4Error::OutputOverflow);
        }
        if offset >= match_len {
            let start = out.len() - offset;
            out.extend_from_within(start..start + match_len);
        } else {
            for _ in 0..match_len {
                let byte = out[out.len() - offset];
                out.push(byte);
            }
        }
    }

    if out.len() != expected {
        return Err(MozLz4Error::LengthMismatch {
            expected,
            actual: out.len(),
        });
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct SessionStore {
    #[serde(default)]
    windows: Vec<SessionWindow>,
    #[serde(default, rename = "selectedWindow")]
    selected_window: usize,
}

#[derive(Debug, Deserialize)]
struct SessionWindow {
    #[serde(default)]
    tabs: Vec<SessionTab>,
    #[serde(default)]
    selected: usize,
}

#[derive(Debug, Deserialize)]
struct SessionTab {
    #[serde(default)]
    entries: Vec<SessionEntry>,
    #[serde(default)]
    index: usize,
    #[serde(default)]
    hidden: bool,
}

#[derive(Debug, Deserialize)]
struct SessionEntry {
    #[serde(default)]
    url: String,
    #[serde(default)]
    title: String,
}

/// Extracts 1-based [`BrowserTab`] rows from a decompressed Firefox `sessionstore` JSON document.
pub(crate) fn parse_firefox_sessionstore_json(json: &str) -> Vec<BrowserTab> {
    let Ok(store) = serde_json::from_str::<SessionStore>(json) else {
        return Vec::new();
    };
    let selected_win = store.selected_window.max(1);
    let mut tabs = Vec::new();

    for (win_zero, window) in store.windows.into_iter().enumerate() {
        let window_index = u32::try_from(win_zero + 1).unwrap_or(u32::MAX);
        let selected_tab = window.selected.max(1);
        let mut emitted_in_window = 0u32;

        for (tab_zero, tab) in window.tabs.into_iter().enumerate() {
            if tab.hidden || tab.entries.is_empty() {
                continue;
            }
            let entry = if tab.index >= 1 && tab.index <= tab.entries.len() {
                &tab.entries[tab.index - 1]
            } else if let Some(last) = tab.entries.last() {
                last
            } else {
                continue;
            };
            let url = entry.url.trim();
            if !usable_page_url(url) {
                continue;
            }
            emitted_in_window = emitted_in_window.saturating_add(1);
            let is_active = (win_zero + 1 == selected_win) && (tab_zero + 1 == selected_tab);
            tabs.push(BrowserTab {
                browser_id: FIREFOX_ID.to_owned(),
                browser_name: FIREFOX_NAME.to_owned(),
                bundle_id: FIREFOX_BUNDLE_ID.to_owned(),
                window_index,
                tab_index: emitted_in_window,
                title: entry.title.trim_matches(['\r', '\n']).to_owned(),
                url: url.to_owned(),
                is_active,
            });
        }
    }
    tabs
}

pub(crate) fn read_mozlz4_tabs(path: &Path) -> Option<Vec<BrowserTab>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() < 12 || meta.len() > MAX_MOZLZ4_COMPRESSED_BYTES {
        return None;
    }
    let compressed = std::fs::read(path).ok()?;
    let decompressed = decompress_mozlz4(&compressed).ok()?;
    let json = std::str::from_utf8(&decompressed).ok()?;
    Some(parse_firefox_sessionstore_json(json))
}

/// Scans a Firefox `Profiles` root directory for the freshest live `recovery.jsonlz4`
/// (with `recovery.baklz4` / `previous.jsonlz4` fallback when `allow_previous` is set).
pub(crate) fn collect_tabs_from_profiles_dir(
    profiles_dir: &Path,
    allow_previous: bool,
) -> Vec<BrowserTab> {
    let Ok(entries) = std::fs::read_dir(profiles_dir) else {
        return Vec::new();
    };
    let mut candidates: Vec<(u8, SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let profile = entry.path();
        if !profile.is_dir() {
            continue;
        }
        let recovery_candidates = [
            (2u8, profile.join("sessionstore-backups/recovery.jsonlz4")),
            (2u8, profile.join("recovery.jsonlz4")),
            (1u8, profile.join("sessionstore-backups/recovery.baklz4")),
        ];
        let mut found_in_profile = false;
        for (tier, path) in recovery_candidates {
            if let Ok(meta) = std::fs::metadata(&path)
                && meta.is_file()
            {
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                candidates.push((tier, mtime, path));
                found_in_profile = true;
                break;
            }
        }
        if !found_in_profile && allow_previous {
            for prev in [
                profile.join("sessionstore-backups/previous.jsonlz4"),
                profile.join("previous.jsonlz4"),
            ] {
                if let Ok(meta) = std::fs::metadata(&prev)
                    && meta.is_file()
                {
                    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                    candidates.push((0u8, mtime, prev));
                    break;
                }
            }
        }
    }
    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, candidate) in candidates {
        if let Some(tabs) = read_mozlz4_tabs(&candidate)
            && !tabs.is_empty()
        {
            return tabs;
        }
    }
    Vec::new()
}

pub(crate) fn active_tab_from_list(tabs: Vec<BrowserTab>) -> Option<ActiveBrowserTab> {
    let chosen = tabs
        .iter()
        .find(|tab| tab.is_active)
        .or_else(|| tabs.first())?;
    Some(ActiveBrowserTab {
        browser_id: chosen.browser_id.clone(),
        browser_name: chosen.browser_name.clone(),
        bundle_id: chosen.bundle_id.clone(),
        title: chosen.title.clone(),
        url: chosen.url.clone(),
    })
}
