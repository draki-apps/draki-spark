//! Persistent emoji frecency and preferred skin-tone storage via plugin KV.

use spark_plugin_guest::HostApi;

use crate::skin_tone::{SkinTone, split_toned_glyph};

pub(crate) const KV_FRECENCY_KEY: &str = "emoji:frecency:v1";
pub(crate) const KV_SKIN_TONE_KEY: &str = "emoji:skin_tone:v1";
const MAX_FRECENCY_ENTRIES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FrecencyEntry {
    pub glyph: String,
    pub count: u32,
    pub last_used_ms: u64,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FrecencyStore {
    entries: Vec<FrecencyEntry>,
}

impl FrecencyStore {
    pub fn load(host: &impl HostApi) -> Self {
        let Some(raw) = host.kv_get(KV_FRECENCY_KEY) else {
            return Self::default();
        };
        Self::decode(&raw)
    }

    pub fn decode(raw: &str) -> Self {
        let mut store = Self::default();
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split('\t');
            let Some(raw_glyph) = parts.next() else {
                continue;
            };
            let Some(count) = parts.next().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let last_used_ms = parts
                .next()
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            if count == 0 {
                continue;
            }
            let Some(canonical) = resolve_catalog_glyph(raw_glyph) else {
                continue;
            };
            if let Some(existing) = store.entries.iter_mut().find(|e| e.glyph == canonical) {
                existing.count = existing.count.saturating_add(count);
                existing.last_used_ms = existing.last_used_ms.max(last_used_ms);
            } else {
                store.entries.push(FrecencyEntry {
                    glyph: canonical.to_owned(),
                    count,
                    last_used_ms,
                });
            }
        }
        store.entries.truncate(MAX_FRECENCY_ENTRIES);
        store
    }

    pub fn encode(&self) -> String {
        self.entries
            .iter()
            .map(|entry| format!("{}\t{}\t{}", entry.glyph, entry.count, entry.last_used_ms))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn save(&self, host: &impl HostApi) -> Result<(), String> {
        host.kv_set(KV_FRECENCY_KEY, &self.encode())
    }

    pub fn record_use(&mut self, glyph: &str, now_ms: u64) -> Option<&'static str> {
        let canonical = resolve_catalog_glyph(glyph)?;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.glyph == canonical) {
            entry.count = entry.count.saturating_add(1);
            entry.last_used_ms = now_ms;
        } else {
            self.entries.push(FrecencyEntry {
                glyph: canonical.to_owned(),
                count: 1,
                last_used_ms: now_ms,
            });
        }
        self.entries.sort_by(|left, right| {
            entry_bonus(right, now_ms)
                .cmp(&entry_bonus(left, now_ms))
                .then_with(|| right.last_used_ms.cmp(&left.last_used_ms))
                .then_with(|| right.count.cmp(&left.count))
        });
        self.entries.truncate(MAX_FRECENCY_ENTRIES);
        Some(canonical)
    }

    pub fn bonus(&self, base_glyph: &str, now_ms: u64) -> i64 {
        self.entries
            .iter()
            .find(|entry| entry.glyph == base_glyph)
            .map_or(0, |entry| entry_bonus(entry, now_ms))
    }

    pub fn count(&self, base_glyph: &str) -> u32 {
        self.entries
            .iter()
            .find(|entry| entry.glyph == base_glyph)
            .map_or(0, |entry| entry.count)
    }
}

fn entry_bonus(entry: &FrecencyEntry, now_ms: u64) -> i64 {
    let freq = i64::from(entry.count.min(25)) * 100;
    let age_ms = now_ms.saturating_sub(entry.last_used_ms);
    let recency = if age_ms <= 3_600_000 {
        900
    } else if age_ms <= 86_400_000 {
        650
    } else if age_ms <= 604_800_000 {
        400
    } else {
        200
    };
    freq + recency
}

pub(crate) fn resolve_catalog_glyph(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (stem, _) = split_toned_glyph(trimmed);
    let stem_no_vs = stem.trim_end_matches('\u{FE0F}');
    crate::catalog::iter()
        .find(|emoji| {
            emoji.glyph == trimmed
                || emoji.glyph == stem
                || emoji.glyph.trim_end_matches('\u{FE0F}') == stem_no_vs
        })
        .map(|emoji| emoji.glyph)
}

pub(crate) fn load_preferred_skin_tone(host: &impl HostApi) -> Option<SkinTone> {
    let raw = host.kv_get(KV_SKIN_TONE_KEY)?;
    SkinTone::from_code(&raw)
}

pub(crate) fn save_preferred_skin_tone(
    host: &impl HostApi,
    tone: Option<SkinTone>,
) -> Result<(), String> {
    let value = tone.map_or("default", SkinTone::code);
    host.kv_set(KV_SKIN_TONE_KEY, value)
}
