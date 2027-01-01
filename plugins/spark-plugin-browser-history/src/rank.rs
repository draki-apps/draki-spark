use spark_plugin_guest::{ActionKind, ResultItem, fuzzy_score, item_action};

pub(crate) struct Entry {
    pub browser: String,
    pub profile: String,
    pub title: String,
    pub url: String,
    pub visit_count: i64,
    pub last_visit_unix_us: i64,
}

pub(crate) fn items(entries: &[Entry], query: &str, limit: u32) -> Vec<ResultItem> {
    let mut items = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let title = if entry.title.trim().is_empty() {
            entry.url.clone()
        } else {
            entry.title.clone()
        };
        let Some(matched) = fuzzy_score(query, &[&title, &entry.url]) else {
            continue;
        };
        items.push(ResultItem {
            id: format!(
                "browser-history:{}:{}:{index}",
                entry.browser, entry.profile
            ),
            title,
            subtitle: entry.url.clone(),
            icon_key: "globe".into(),
            badge: Some(entry.browser.clone()),
            path: None,
            preview_text: None,
            autocomplete: None,
            score: blended(matched, entry.last_visit_unix_us, entry.visit_count),
            primary_action: item_action(
                "open",
                "Open",
                "↩",
                ActionKind::OpenUrl,
                entry.url.clone(),
            ),
            secondary_actions: vec![item_action(
                "copy-url",
                "Copy URL",
                "⌘C",
                ActionKind::CopyText,
                entry.url.clone(),
            )],
            control: None,
        });
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}

pub(crate) fn blended(match_score: i64, last_visit_unix_us: i64, visit_count: i64) -> i64 {
    let recency_secs = last_visit_unix_us.saturating_div(1_000_000).max(0);
    let visits = visit_count.clamp(0, 999);
    match_score
        .saturating_mul(10_000_000_000_000)
        .saturating_add(recency_secs.saturating_mul(1_000))
        .saturating_add(visits)
}

pub(crate) fn chrome_to_unix_us(raw: &str) -> i64 {
    const OFFSET_US: i64 = 11_644_473_600_000_000;
    raw.parse::<i64>()
        .unwrap_or(0)
        .saturating_sub(OFFSET_US)
        .max(0)
}

pub(crate) fn safari_to_unix_us(raw: &str) -> i64 {
    const OFFSET_SECS: f64 = 978_307_200.0;
    let cf = raw.parse::<f64>().unwrap_or(0.0);
    if !cf.is_finite() {
        return 0;
    }
    let unix_secs = cf + OFFSET_SECS;
    if unix_secs <= 0.0 {
        return 0;
    }
    let micros = unix_secs * 1_000_000.0;
    if micros >= i64::MAX as f64 {
        i64::MAX
    } else {
        micros as i64
    }
}

pub(crate) fn cap(mut entries: Vec<Entry>) -> Vec<Entry> {
    let mut index = std::collections::HashMap::<String, usize>::new();
    let mut merged = Vec::new();
    for entry in entries.drain(..) {
        let key = format!("{}\n{}", entry.browser, entry.url);
        if let Some(slot) = index.get(&key).copied() {
            merge(&mut merged[slot], entry);
        } else {
            index.insert(key, merged.len());
            merged.push(entry);
        }
    }
    merged.sort_by(|left, right| {
        right
            .last_visit_unix_us
            .cmp(&left.last_visit_unix_us)
            .then_with(|| left.url.cmp(&right.url))
    });
    merged.truncate(800);
    merged
}

fn merge(existing: &mut Entry, entry: Entry) {
    if entry.last_visit_unix_us >= existing.last_visit_unix_us {
        existing.last_visit_unix_us = entry.last_visit_unix_us;
        existing.profile = entry.profile;
        if !entry.title.trim().is_empty() {
            existing.title = entry.title;
        }
    } else if existing.title.trim().is_empty() && !entry.title.trim().is_empty() {
        existing.title = entry.title;
    }
    existing.visit_count = existing.visit_count.max(entry.visit_count);
}
