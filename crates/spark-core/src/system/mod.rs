//! Local system commands: lock, power, settings, theme, Spark settings tabs, and index reload.

use std::cell::RefCell;
use std::sync::OnceLock;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::i18n::{DEFAULT_LOCALE, ZH_CN_LOCALE, t_for};
use crate::model::{ItemAction, ItemKind, SearchItem};

use catalog::{COMMANDS, SPARK_COMMANDS, SystemCommand};

mod catalog;
mod exec;
mod platform;

const MAX_SYSTEM_QUERY_BYTES: usize = 256;

struct CachedCommand {
    raw: &'static SystemCommand,
    en_title: String,
    en_subtitle: String,
    zh_title: String,
    zh_subtitle: String,
}

thread_local! {
    static SYSTEM_MATCHER: RefCell<(Matcher, Vec<char>)> =
        RefCell::new((new_matcher(), Vec::with_capacity(64)));
}

fn cached_catalog() -> &'static [CachedCommand] {
    static CATALOG: OnceLock<Vec<CachedCommand>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        COMMANDS
            .iter()
            .chain(SPARK_COMMANDS.iter())
            .map(|cmd| CachedCommand {
                raw: cmd,
                en_title: t_for(DEFAULT_LOCALE, cmd.title_key),
                en_subtitle: t_for(DEFAULT_LOCALE, cmd.subtitle_key),
                zh_title: t_for(ZH_CN_LOCALE, cmd.title_key),
                zh_subtitle: t_for(ZH_CN_LOCALE, cmd.subtitle_key),
            })
            .collect()
    })
}

fn with_system_matcher<R>(f: impl FnOnce(&mut Matcher, &mut Vec<char>) -> R) -> R {
    SYSTEM_MATCHER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut guard) => {
            let (matcher, buffer) = &mut *guard;
            buffer.clear();
            f(matcher, buffer)
        }
        Err(_) => {
            let mut matcher = new_matcher();
            let mut buffer = Vec::new();
            f(&mut matcher, &mut buffer)
        }
    })
}

#[inline]
fn clamp_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Fuzzy-matches built-in OS and Spark system commands by title, id, and EN/ZH keywords.
pub fn search_system_commands(query: &str, limit: usize) -> Vec<SearchItem> {
    let query = clamp_utf8(query.trim(), MAX_SYSTEM_QUERY_BYTES).trim();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let zh = crate::preferences::is_zh_display_locale();
    let query_has_cjk = contains_cjk(query);
    let mut items: Vec<SearchItem> = with_system_matcher(|matcher, buffer| {
        cached_catalog()
            .iter()
            .filter_map(|entry| {
                let score =
                    score_cached_command(entry, query, query_has_cjk, &pattern, matcher, buffer)?;
                Some(cached_command_item(entry, score, zh))
            })
            .collect()
    });
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.title.cmp(&right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
    items.truncate(limit);
    items
}

/// Runs an allowlisted system command using direct `argv` execution (zero shell interpolation).
///
/// Local Spark commands (`reload`, `spark-settings`, `spark-hotkeys`, `spark-permissions`,
/// `spark-sync`, `spark-help`) do not spawn an OS process. Unknown or malformed ids fail cleanly.
pub fn execute_system_command(command_id: &str) -> anyhow::Result<String> {
    let trimmed = command_id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(char::is_control) {
        anyhow::bail!("invalid system command identifier");
    }
    let normalized = trimmed.to_ascii_lowercase();
    if let Some(local_msg) = local_command_message(&normalized) {
        return Ok(local_msg.to_string());
    }
    let plan = platform::host_plan(&normalized)
        .ok_or_else(|| anyhow::anyhow!("unknown system command `{normalized}`"))?;
    platform::execute_plan(&normalized, plan)?;
    Ok(platform::success_message(&normalized).to_string())
}

fn local_command_message(command_id: &str) -> Option<&'static str> {
    match command_id {
        "reload" => Some("Reloading application index"),
        "spark-settings" => Some("Opening Spark Settings"),
        "spark-hotkeys" => Some("Opening Spark Hotkeys"),
        "spark-permissions" => Some("Opening Spark Permissions"),
        "spark-sync" => Some("Opening Spark Sync"),
        "spark-help" => Some("Opening Spark Help"),
        _ => None,
    }
}

fn new_matcher() -> Matcher {
    let mut config = Config::DEFAULT;
    config.prefer_prefix = true;
    Matcher::new(config)
}

fn score_cached_command(
    entry: &CachedCommand,
    query: &str,
    query_has_cjk: bool,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<i64> {
    let command = entry.raw;
    let mut best: Option<u32> = None;
    consider_field(&entry.en_title, pattern, matcher, buffer, &mut best);
    consider_field(&entry.zh_title, pattern, matcher, buffer, &mut best);
    consider_field(command.id, pattern, matcher, buffer, &mut best);
    for keyword in command.keywords {
        consider_field(keyword, pattern, matcher, buffer, &mut best);
    }
    let id_exact = command.id.eq_ignore_ascii_case(query);
    let title_exact =
        entry.en_title.eq_ignore_ascii_case(query) || entry.zh_title.eq_ignore_ascii_case(query);
    let keyword_exact = command
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(query));
    let keyword_cjk = query_has_cjk
        && (cjk_keyword_hit(query, &entry.zh_title)
            || command
                .keywords
                .iter()
                .any(|keyword| cjk_keyword_hit(query, keyword)));
    if best.is_none() && !id_exact && !title_exact && !keyword_exact && !keyword_cjk {
        return None;
    }
    let mut score = i64::from(best.unwrap_or(0));
    if id_exact {
        score += 20_000;
    }
    if title_exact {
        score += 5_000;
    } else if keyword_exact || keyword_cjk {
        score += 500;
    }
    Some(score)
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

/// Chinese queries have no word spaces. A CJK keyword hits when the query contains
/// a `>= 2`-char CJK keyword (`请重启电脑` → `重启`) or is a `>= 2`-char CJK substring
/// of the command's Chinese title/alias (`回收` → `清空回收站`).
fn cjk_keyword_hit(query: &str, keyword: &str) -> bool {
    if !contains_cjk(keyword) {
        return false;
    }
    let kw = keyword.trim();
    let q = query.trim();
    if kw.chars().count() < 2 || q.chars().count() < 2 {
        return false;
    }
    if q.is_ascii() || kw.is_ascii() {
        let q_low = q.to_lowercase();
        let kw_low = kw.to_lowercase();
        q_low.contains(&kw_low) || kw_low.contains(&q_low)
    } else {
        q.contains(kw) || kw.contains(q)
    }
}

fn consider_field(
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

fn cached_command_item(entry: &CachedCommand, score: i64, zh: bool) -> SearchItem {
    let (title, subtitle) = if zh {
        (entry.zh_title.clone(), entry.zh_subtitle.clone())
    } else {
        (entry.en_title.clone(), entry.en_subtitle.clone())
    };
    SearchItem {
        id: format!("system:{}", entry.raw.id),
        title,
        subtitle,
        kind: ItemKind::SystemCommand,
        icon_key: entry.raw.icon_key.to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::RunSystemCommand {
            command_id: entry.raw.id.to_string(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

#[cfg(test)]
fn command_item_for_locale(command: &SystemCommand, score: i64, zh: bool) -> SearchItem {
    let locale = if zh { ZH_CN_LOCALE } else { DEFAULT_LOCALE };
    SearchItem {
        id: format!("system:{}", command.id),
        title: t_for(locale, command.title_key),
        subtitle: t_for(locale, command.subtitle_key),
        kind: ItemKind::SystemCommand,
        icon_key: command.icon_key.to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::RunSystemCommand {
            command_id: command.id.to_string(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_hardening;

#[cfg(test)]
mod spark_command_tests {
    use super::*;

    #[test]
    fn spark_launcher_commands_are_searchable_bilingual_and_locally_executable() {
        let expected = [
            ("Spark Settings", "spark-settings", "Spark 设置"),
            ("Spark Hotkeys", "spark-hotkeys", "Spark 快捷键"),
            ("Spark Permissions", "spark-permissions", "Spark 权限"),
            ("Spark Sync", "spark-sync", "Spark 同步"),
            ("Spark Help", "spark-help", "Spark 帮助文档"),
        ];
        for (title, id, zh_title) in expected {
            let hits = search_system_commands(title, 5);
            assert!(!hits.is_empty(), "missing search hit for {title}");
            assert_eq!(hits[0].id, format!("system:{id}"));
            assert_eq!(hits[0].title, title);
            assert!(execute_system_command(id).is_ok(), "execute {id}");

            let cmd = SPARK_COMMANDS.iter().find(|c| c.id == id).unwrap();
            assert_eq!(command_item_for_locale(cmd, 10, true).title, zh_title);
        }
        assert_eq!(
            search_system_commands("webdav", 5)[0].id,
            "system:spark-sync"
        );
        assert_eq!(
            search_system_commands("Spark 帮助", 5)[0].id,
            "system:spark-help"
        );
    }
}
