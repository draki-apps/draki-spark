use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};

use super::index::AppEntry;
use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};
use crate::pinyin::{MatchClass, MatchMode};

const EXACT_NAME_BONUS: i64 = 4_000;
const CAMEL_ACRONYM_BONUS: i64 = 1_300;
const FULL_PINYIN_BONUS: i64 = 1_200;
const INITIALS_PINYIN_BONUS: i64 = 950;
const EXACT_KEYWORD_BONUS: i64 = 800;

/// Immutable search metadata precomputed once per [`AppEntry`] at index build time.
#[derive(Debug)]
pub(super) struct PrecomputedAppMeta {
    pub(super) id: String,
    camel_initials: Vec<String>,
    name_has_cjk: bool,
    cjk_keyword_indices: Vec<usize>,
}

impl PrecomputedAppMeta {
    pub(super) fn from_entry(entry: &AppEntry) -> Self {
        let mut camel_initials = Vec::new();
        push_acronym_keys(&entry.name, &mut camel_initials);
        let mut cjk_keyword_indices = Vec::new();
        for (idx, keyword) in entry.keywords.iter().enumerate() {
            if !keyword.contains('.') {
                push_acronym_keys(keyword, &mut camel_initials);
            }
            if !keyword.is_empty() && contains_cjk(keyword) {
                cjk_keyword_indices.push(idx);
            }
        }
        Self {
            id: entry_id(entry),
            camel_initials,
            name_has_cjk: !entry.name.is_empty() && contains_cjk(&entry.name),
            cjk_keyword_indices,
        }
    }
}

/// Per-query invariants computed once per [`super::AppIndex::search`] invocation.
pub(super) struct QueryPrep<'a> {
    pub(super) trimmed: &'a str,
    pub(super) pattern: Pattern,
    camel_query_lower: Option<String>,
    cjk_query_lower: Option<String>,
    pinyin_eligible: bool,
}

impl<'a> QueryPrep<'a> {
    pub(super) fn new(trimmed: &'a str) -> Self {
        let camel_query_lower = (trimmed.len() >= 2
            && trimmed.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| trimmed.to_ascii_lowercase());
        let cjk_query_lower = if contains_cjk(trimmed) {
            let lower = trimmed.to_lowercase();
            (lower.chars().count() >= 2).then_some(lower)
        } else {
            None
        };
        let pinyin_eligible = !trimmed.is_empty() && (!trimmed.is_ascii() || trimmed.len() >= 2);
        Self {
            trimmed,
            pattern: Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart),
            camel_query_lower,
            cjk_query_lower,
            pinyin_eligible,
        }
    }
}

pub(super) fn match_base_prepared(
    entry: &AppEntry,
    meta: &PrecomputedAppMeta,
    prep: &QueryPrep<'_>,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let fuzzy = best_fuzzy(entry, &prep.pattern, matcher, buffer);
    let name_exact = entry.name.eq_ignore_ascii_case(prep.trimmed);
    let keyword_exact = entry
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(prep.trimmed));
    let camel_hit = prep
        .camel_query_lower
        .as_deref()
        .is_some_and(|q| meta.camel_initials.iter().any(|init| init.starts_with(q)));
    let pinyin_class =
        if prep.pinyin_eligible && (meta.name_has_cjk || !meta.cjk_keyword_indices.is_empty()) {
            best_pinyin_class_indexed(entry, meta, prep.trimmed)
        } else {
            None
        };
    let cjk_hit = prep
        .cjk_query_lower
        .as_deref()
        .is_some_and(|ql| cjk_entry_hit_lower(entry, ql))
        || matches!(
            pinyin_class,
            Some(MatchClass::ExactPrefix | MatchClass::HanSubstring)
        );
    let pinyin_hit = matches!(
        pinyin_class,
        Some(MatchClass::FullPinyin | MatchClass::Initials)
    );

    if fuzzy.is_none() && !name_exact && !keyword_exact && !camel_hit && !cjk_hit && !pinyin_hit {
        return None;
    }

    let mut base = i64::from(fuzzy.unwrap_or(0));
    if cjk_hit || camel_hit || pinyin_hit {
        base = base.max(80);
    }
    if name_exact {
        base += EXACT_NAME_BONUS;
    } else if camel_hit {
        base += CAMEL_ACRONYM_BONUS;
    } else if matches!(pinyin_class, Some(MatchClass::FullPinyin)) {
        base += FULL_PINYIN_BONUS;
    } else if matches!(pinyin_class, Some(MatchClass::Initials)) {
        base += INITIALS_PINYIN_BONUS;
    } else if keyword_exact || cjk_hit {
        base += EXACT_KEYWORD_BONUS;
    }
    Some(base)
}

/// True when `query` (`>= 2` ASCII alphanumeric chars) matches camelCase, PascalCase,
/// or multi-word initials of `text` with zero heap allocations.
pub(crate) fn matches_camel_acronym(text: &str, query: &str) -> bool {
    let query = query.trim();
    if query.len() < 2 || !query.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return false;
    }
    let qbytes = query.as_bytes();
    let mut camel_len = 0_usize;
    let mut camel_ok = true;
    for_each_camel_initial(text, |ch| {
        if camel_len < qbytes.len() && !ch.eq_ignore_ascii_case(&(qbytes[camel_len] as char)) {
            camel_ok = false;
        }
        camel_len += 1;
    });
    if camel_ok && camel_len >= qbytes.len().max(2) {
        return true;
    }

    let mut word_len = 0_usize;
    let mut word_ok = true;
    for ch in text
        .split(|c: char| !c.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_lowercase)
    {
        if word_len < qbytes.len() && ch != (qbytes[word_len].to_ascii_lowercase() as char) {
            word_ok = false;
        }
        word_len += 1;
    }
    word_ok && word_len >= qbytes.len().max(2)
}

fn best_pinyin_class_indexed(
    entry: &AppEntry,
    meta: &PrecomputedAppMeta,
    trimmed_query: &str,
) -> Option<MatchClass> {
    let mut best: Option<MatchClass> = None;
    if meta.name_has_cjk {
        consider_pinyin_cjk_field(&entry.name, trimmed_query, &mut best);
    }
    for &idx in &meta.cjk_keyword_indices {
        if let Some(keyword) = entry.keywords.get(idx) {
            consider_pinyin_cjk_field(keyword, trimmed_query, &mut best);
        }
    }
    best
}

fn consider_pinyin_cjk_field(field: &str, trimmed: &str, best: &mut Option<MatchClass>) {
    let Some(class) = crate::pinyin::match_name(field, trimmed, MatchMode::Browse) else {
        return;
    };
    if matches!(class, MatchClass::LiteralSubstring) {
        return;
    }
    *best = Some(best.map_or(class, |prev| prev.min(class)));
}

fn push_acronym_keys(text: &str, out: &mut Vec<String>) {
    let mut camel = String::new();
    for_each_camel_initial(text, |ch| camel.push(ch));
    if camel.len() >= 2 && !out.contains(&camel) {
        out.push(camel);
    }
    let words: String = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_lowercase)
        .collect();
    if words.len() >= 2 && !out.contains(&words) {
        out.push(words);
    }
}

fn for_each_camel_initial(text: &str, mut emit: impl FnMut(char)) {
    let mut prev: Option<char> = None;
    let mut iter = text.chars().peekable();
    while let Some(curr) = iter.next() {
        let next = iter.peek().copied();
        if curr.is_ascii_alphanumeric() {
            let word_start = prev.is_none_or(|p| !p.is_alphanumeric());
            let lower_to_upper = prev.is_some_and(char::is_lowercase) && curr.is_uppercase();
            let acronym_to_word = prev.is_some_and(char::is_uppercase)
                && curr.is_uppercase()
                && next.is_some_and(char::is_lowercase);
            let alpha_to_digit = prev.is_some_and(char::is_alphabetic) && curr.is_ascii_digit();
            if word_start || lower_to_upper || acronym_to_word || alpha_to_digit {
                emit(curr.to_ascii_lowercase());
            }
        }
        prev = Some(curr);
    }
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

fn cjk_field_hit(field: &str, query_lower: &str) -> bool {
    let field_lower = field.trim().to_lowercase();
    if field_lower.chars().count() < 2 {
        return false;
    }
    field_lower.contains(query_lower) || query_lower.contains(&field_lower)
}

fn cjk_entry_hit_lower(entry: &AppEntry, query_lower: &str) -> bool {
    cjk_field_hit(&entry.name, query_lower)
        || entry
            .keywords
            .iter()
            .any(|keyword| cjk_field_hit(keyword, query_lower))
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

pub(super) fn app_item_with_id(entry: &AppEntry, id: &str, score: i64) -> SearchItem {
    let title = display_title(entry);
    SearchItem {
        id: id.to_owned(),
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
