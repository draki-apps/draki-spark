use nucleo_matcher::pattern::Pattern;
use nucleo_matcher::{Matcher, Utf32Str};

use super::index::AppEntry;
use crate::model::{ItemAction, ItemKind, NamedAction, SearchItem};
use crate::pinyin::{MatchClass, MatchMode};

const EXACT_NAME_BONUS: i64 = 4_000;
const CAMEL_ACRONYM_BONUS: i64 = 1_300;
const FULL_PINYIN_BONUS: i64 = 1_200;
const INITIALS_PINYIN_BONUS: i64 = 950;
const EXACT_KEYWORD_BONUS: i64 = 800;

pub(super) fn match_base(
    entry: &AppEntry,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let trimmed = query.trim();
    let fuzzy = best_fuzzy(entry, pattern, matcher, buffer);
    let name_exact = entry.name.eq_ignore_ascii_case(trimmed);
    let keyword_exact = entry
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(trimmed));
    let camel_hit = entry_matches_camel_acronym(entry, trimmed);
    let pinyin_class = best_pinyin_class(entry, trimmed);
    let cjk_hit = cjk_entry_hit(entry, trimmed)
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
/// or multi-word initials of `text` (e.g. `WeChat` -> `wc`, `OneNote` -> `on`, `iTerm2` -> `it`).
pub(crate) fn matches_camel_acronym(text: &str, query: &str) -> bool {
    let query = query.trim();
    if query.len() < 2 || !query.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return false;
    }
    let query_lower = query.to_ascii_lowercase();
    let camel = extract_camel_initials(text);
    if camel.len() >= 2 && camel.starts_with(&query_lower) {
        return true;
    }
    let words: String = text
        .split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_lowercase)
        .collect();
    words.len() >= 2 && words.starts_with(&query_lower)
}

/// Best Pinyin match class across `entry.name` and `entry.keywords` for CJK app titles/aliases.
pub(crate) fn best_pinyin_class(entry: &AppEntry, query: &str) -> Option<MatchClass> {
    let mut best: Option<MatchClass> = None;
    consider_pinyin(&entry.name, query, &mut best);
    for keyword in &entry.keywords {
        consider_pinyin(keyword, query, &mut best);
    }
    best
}

fn consider_pinyin(field: &str, query: &str, best: &mut Option<MatchClass>) {
    let trimmed = query.trim();
    if field.is_empty() || trimmed.is_empty() || !contains_cjk(field) {
        return;
    }
    if trimmed.is_ascii() && trimmed.len() < 2 {
        return;
    }
    let Some(class) = crate::pinyin::match_name(field, trimmed, MatchMode::Browse) else {
        return;
    };
    if matches!(class, MatchClass::LiteralSubstring) {
        return;
    }
    *best = Some(best.map_or(class, |prev| prev.min(class)));
}

fn entry_matches_camel_acronym(entry: &AppEntry, query: &str) -> bool {
    matches_camel_acronym(&entry.name, query)
        || entry
            .keywords
            .iter()
            .any(|keyword| !keyword.contains('.') && matches_camel_acronym(keyword, query))
}

fn extract_camel_initials(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (idx, &curr) in chars.iter().enumerate() {
        if !curr.is_ascii_alphanumeric() {
            continue;
        }
        let prev = idx.checked_sub(1).map(|i| chars[i]);
        let next = chars.get(idx + 1).copied();
        let word_start = prev.is_none_or(|p| !p.is_alphanumeric());
        let lower_to_upper = prev.is_some_and(char::is_lowercase) && curr.is_uppercase();
        let acronym_to_word = prev.is_some_and(char::is_uppercase)
            && curr.is_uppercase()
            && next.is_some_and(char::is_lowercase);
        let alpha_to_digit = prev.is_some_and(char::is_alphabetic) && curr.is_ascii_digit();
        if word_start || lower_to_upper || acronym_to_word || alpha_to_digit {
            out.push(curr.to_ascii_lowercase());
        }
    }
    out
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

fn cjk_text_hit(field: &str, query: &str) -> bool {
    if !contains_cjk(query) {
        return false;
    }
    let query = query.trim().to_lowercase();
    let field = field.trim().to_lowercase();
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

pub(crate) fn app_item(entry: &AppEntry, score: i64) -> SearchItem {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::AppIndex;

    fn app(name: &str, path: &str, keywords: &[&str]) -> AppEntry {
        AppEntry {
            name: name.to_string(),
            path: path.to_string(),
            bundle_id: None,
            is_setting: false,
            keywords: keywords.iter().map(|kw| (*kw).to_string()).collect(),
        }
    }

    #[test]
    fn camel_case_acronyms_match_wechat_onenote_and_iterm2() {
        assert!(matches_camel_acronym("WeChat", "wc"));
        assert!(matches_camel_acronym("WeChat", "WC"));
        assert!(matches_camel_acronym("OneNote", "on"));
        assert!(matches_camel_acronym("iTerm2", "it"));
        assert!(matches_camel_acronym("iTerm2", "it2"));
        assert!(matches_camel_acronym("Visual Studio Code", "vsc"));
        assert!(matches_camel_acronym("PDFExpert", "pe"));
        assert!(!matches_camel_acronym("Safari", "s"));
        assert!(!matches_camel_acronym("Notes", "no"));

        let index = AppIndex::from_entries(vec![
            app("Watchtower", "/Applications/Watchtower.app", &[]),
            app("WeChat", "/Applications/WeChat.app", &["微信"]),
            app("Console", "/Applications/Console.app", &[]),
            app("OneNote", "/Applications/OneNote.app", &[]),
            app("Activity Monitor", "/Applications/ActivityMonitor.app", &[]),
            app("iTerm2", "/Applications/iTerm2.app", &[]),
        ]);
        assert_eq!(index.search("wc", 5)[0].title, "WeChat");
        assert_eq!(index.search("on", 5)[0].title, "OneNote");
        assert_eq!(index.search("it", 5)[0].title, "iTerm2");
    }

    #[test]
    fn pinyin_full_and_initials_match_cjk_app_names_and_keywords() {
        let index = AppIndex::from_entries(vec![
            app("WeChat", "/Applications/WeChat.app", &["微信"]),
            app(
                "NetEase Music",
                "/Applications/NetEaseMusic.app",
                &["网易云音乐"],
            ),
            app("企业微信", "/Applications/WeCom.app", &[]),
        ]);
        assert_eq!(index.search("wx", 5)[0].title, "WeChat");
        assert_eq!(index.search("weixin", 5)[0].title, "WeChat");
        assert_eq!(index.search("wyy", 5)[0].title, "NetEase Music");
        assert_eq!(index.search("wangyiyun", 5)[0].title, "NetEase Music");
        assert_eq!(index.search("qywx", 5)[0].title, "企业微信");
    }
}
