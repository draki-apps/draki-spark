use spark_plugin_guest::{ResultItem, action_exec, fuzzy_score};

use crate::presets::{PRESETS, Preset};

pub(crate) fn search(query: &str, triggered: bool, limit: u32) -> Vec<ResultItem> {
    let query = query.trim();
    if query.is_empty() {
        if !triggered {
            return Vec::new();
        }
        return limit_items(
            PRESETS
                .iter()
                .map(|preset| item(preset, preset.rank))
                .collect(),
            limit,
        );
    }
    let normalized = normalize_query(query);
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    let mut items = Vec::new();
    for preset in PRESETS {
        let Some(score) = score_preset(query, &normalized, &tokens, preset) else {
            continue;
        };
        items.push(item(preset, score));
    }
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
    });
    limit_items(items, limit)
}

fn score_preset(
    raw_query: &str,
    normalized_query: &str,
    tokens: &[&str],
    preset: &Preset,
) -> Option<i64> {
    let fields = fields(preset);
    if exact(raw_query, normalized_query, preset) {
        return Some(1_000_000 + preset.rank);
    }
    let multi_token_hit = !tokens.is_empty()
        && tokens.iter().all(|token| {
            fields
                .iter()
                .any(|field| fuzzy_score(token, &[field]).is_some())
        });
    let base = match fuzzy_score(raw_query, &fields) {
        Some(score) => Some(score),
        None if multi_token_hit => Some(600),
        None => None,
    }?;
    let mut score = base + (preset.rank / 10);
    if alias_or_title_prefix(normalized_query, preset) {
        score += 200_000;
    } else if multi_token_hit && tokens.len() > 1 {
        score += 50_000;
    }
    Some(score)
}

fn normalize_query(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    let mut pending_space = false;
    for ch in query.trim().chars() {
        if ch.is_whitespace() || matches!(ch, '-' | '_') {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        out.extend(ch.to_lowercase());
    }
    out
}

pub(crate) fn resolve<'a>(action_id: &'a str, payload: &'a str) -> Option<&'static Preset> {
    find(action_id).or_else(|| find(payload))
}

pub(crate) fn toast(preset: &Preset) -> String {
    format!("Moved window to {}", preset.title)
}

fn find(raw: &str) -> Option<&'static Preset> {
    let key = raw.trim();
    if key.is_empty() {
        return None;
    }
    let norm = normalize_query(key);
    PRESETS.iter().find(|preset| exact(key, &norm, preset))
}

fn fields(preset: &Preset) -> Vec<&str> {
    let mut fields = Vec::with_capacity(4 + preset.aliases.len());
    fields.push(preset.title);
    fields.push(preset.title_zh);
    fields.push(preset.subtitle);
    fields.push(preset.id);
    fields.extend_from_slice(preset.aliases);
    fields
}

fn exact(raw_query: &str, normalized_query: &str, preset: &Preset) -> bool {
    preset.title.eq_ignore_ascii_case(raw_query)
        || preset.title.eq_ignore_ascii_case(normalized_query)
        || preset.title_zh == raw_query
        || preset.id.eq_ignore_ascii_case(raw_query)
        || preset.aliases.iter().any(|alias| {
            alias.eq_ignore_ascii_case(raw_query) || alias.eq_ignore_ascii_case(normalized_query)
        })
}

fn alias_or_title_prefix(normalized_query: &str, preset: &Preset) -> bool {
    if normalized_query.is_empty() {
        return false;
    }
    starts_with_ascii_ci(preset.title, normalized_query)
        || preset
            .aliases
            .iter()
            .any(|alias| starts_with_ascii_ci(alias, normalized_query))
}

fn starts_with_ascii_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn item(preset: &Preset, score: i64) -> ResultItem {
    ResultItem {
        id: format!("window-manager:{}", preset.id),
        title: format!("{} / {}", preset.title, preset.title_zh),
        subtitle: preset.subtitle.into(),
        icon_key: "display".into(),
        badge: Some("Window".into()),
        path: None,
        preview_text: None,
        autocomplete: Some(format!("wm {}", preset.id)),
        score,
        primary_action: action_exec(preset.id, preset.title, preset.id),
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    if limit > 0 {
        items.truncate(usize::try_from(limit).unwrap_or(items.len()));
    }
    items
}
