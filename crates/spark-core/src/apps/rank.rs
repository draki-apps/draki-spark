use nucleo_matcher::pattern::Pattern;
use nucleo_matcher::{Matcher, Utf32Str};

use super::index::AppEntry;
use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};

const EXACT_NAME_BONUS: i64 = 4_000;
const EXACT_KEYWORD_BONUS: i64 = 800;

pub(super) fn match_base(
    entry: &AppEntry,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let fuzzy = best_fuzzy(entry, pattern, matcher, buffer);
    let name_exact = entry.name.eq_ignore_ascii_case(query);
    let keyword_exact = entry
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(query));
    let cjk_hit = cjk_entry_hit(entry, query);
    if fuzzy.is_none() && !name_exact && !keyword_exact && !cjk_hit {
        return None;
    }
    let mut base = i64::from(fuzzy.unwrap_or(0));
    if cjk_hit {
        base = base.max(60);
    }
    if name_exact {
        base += EXACT_NAME_BONUS;
    } else if keyword_exact || cjk_hit {
        base += EXACT_KEYWORD_BONUS;
    }
    Some(base)
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

fn cjk_text_hit(field: &str, query: &str) -> bool {
    if !contains_cjk(query) {
        return false;
    }
    let query = query.trim().to_ascii_lowercase();
    let field = field.trim().to_ascii_lowercase();
    if query.chars().count() < 2 || field.chars().count() < 2 {
        return false;
    }
    field.contains(&query) || query.contains(&field)
}

fn cjk_entry_hit(entry: &AppEntry, query: &str) -> bool {
    cjk_text_hit(&entry.name, query)
        || entry
            .keywords
            .iter()
            .any(|keyword| cjk_text_hit(keyword, query))
}

fn best_fuzzy(
    entry: &AppEntry,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<u32> {
    let mut best = None;
    score_field(&entry.name, pattern, matcher, buffer, &mut best);
    for keyword in &entry.keywords {
        score_field(keyword, pattern, matcher, buffer, &mut best);
    }
    best
}

fn score_field(
    field: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
    best: &mut Option<u32>,
) {
    if field.is_empty() {
        return;
    }
    let Some(score) = pattern.score(Utf32Str::new(field, buffer), matcher) else {
        return;
    };
    *best = Some(best.map_or(score, |current| current.max(score)));
}

pub(super) fn entry_id(entry: &AppEntry) -> String {
    let prefix = if entry.is_setting { "setting" } else { "app" };
    format!("{prefix}:{}", entry.path)
}

pub(super) fn app_item(entry: &AppEntry, score: i64) -> SearchItem {
    let title = display_title(entry);
    SearchItem {
        id: entry_id(entry),
        title: title.clone(),
        subtitle: if entry.is_setting {
            entry
                .bundle_id
                .clone()
                .unwrap_or_else(|| entry.path.clone())
        } else {
            entry.path.clone()
        },
        kind: if entry.is_setting {
            ItemKind::SystemSetting
        } else {
            ItemKind::Application
        },
        icon_key: if entry.is_setting { "setting" } else { "app" }.to_string(),
        path: Some(entry.path.clone()),
        preview_text: None,
        badge: None,
        autocomplete: Some(title),
        score,
        primary_action: ItemAction::OpenPath {
            path: entry.path.clone(),
        },
        secondary_actions: path_actions(&entry.path),

        control: None,
    }
}

fn display_title(entry: &AppEntry) -> String {
    if crate::preferences::is_zh_display_locale()
        && (entry.is_setting || entry.path.starts_with("/System/"))
        && let Some(zh) = entry.keywords.iter().find(|keyword| contains_cjk(keyword))
    {
        return zh.clone();
    }
    entry.name.clone()
}

fn path_actions(path: &str) -> Vec<NamedAction> {
    vec![
        NamedAction::new(
            "reveal-in-finder",
            "Reveal in Finder",
            "Cmd+R",
            ItemAction::RevealInFinder {
                path: path.to_string(),
            },
        )
        .with_icon("finder"),
        NamedAction::new(
            "copy-path",
            "Copy Path",
            "Cmd+Shift+C",
            ItemAction::CopyPath {
                path: path.to_string(),
            },
        )
        .with_icon("copy"),
    ]
}
