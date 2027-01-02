//! Local system commands: lock, power, settings, theme, Spark settings tabs, and index reload.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::i18n::{DEFAULT_LOCALE, ZH_CN_LOCALE, t_for};
use crate::model::{ItemAction, ItemKind, SearchItem};

use catalog::{COMMANDS, SPARK_COMMANDS, SystemCommand};

mod catalog;
mod platform;

/// Fuzzy-matches built-in OS and Spark system commands by title, id, and keywords.
pub fn search_system_commands(query: &str, limit: usize) -> Vec<SearchItem> {
    let query = query.trim();
    if query.is_empty() || limit == 0 {
        return Vec::new();
    }
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut matcher = new_matcher();
    let mut buffer = Vec::new();
    let mut items: Vec<SearchItem> = COMMANDS
        .iter()
        .chain(SPARK_COMMANDS.iter())
        .filter_map(|command| score_command(command, query, &pattern, &mut matcher, &mut buffer))
        .map(|(score, command)| command_item(command, score))
        .collect();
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

/// Runs an allowlisted system command without waiting for it to finish.
///
/// Local Spark commands (`reload`, `spark-settings`, `spark-hotkeys`, `spark-permissions`,
/// `spark-sync`, `spark-help`) do not spawn an OS process. Unknown ids return an error.
pub fn execute_system_command(command_id: &str) -> anyhow::Result<String> {
    let command_id = command_id.trim().to_ascii_lowercase();
    if let Some(local_msg) = local_command_message(&command_id) {
        return Ok(local_msg.to_string());
    }
    let argv = platform::command_argv(&command_id)
        .ok_or_else(|| anyhow::anyhow!("unknown system command `{command_id}`"))?;
    platform::spawn_detached(argv)?;
    Ok(platform::success_message(&command_id).to_string())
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

fn score_command<'a>(
    command: &'a SystemCommand,
    query: &str,
    pattern: &Pattern,
    matcher: &mut Matcher,
    buffer: &mut Vec<char>,
) -> Option<(i64, &'a SystemCommand)> {
    let en_title = t_for(DEFAULT_LOCALE, command.title_key);
    let zh_title = t_for(ZH_CN_LOCALE, command.title_key);
    let mut best: Option<u32> = None;
    consider_field(&en_title, pattern, matcher, buffer, &mut best);
    consider_field(command.id, pattern, matcher, buffer, &mut best);
    for keyword in command.keywords {
        consider_field(keyword, pattern, matcher, buffer, &mut best);
    }
    let id_exact = command.id.eq_ignore_ascii_case(query);
    let title_exact = en_title.eq_ignore_ascii_case(query) || zh_title.eq_ignore_ascii_case(query);
    let keyword_exact = command
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(query));
    let keyword_cjk = cjk_keyword_hit(query, &zh_title)
        || command
            .keywords
            .iter()
            .any(|keyword| cjk_keyword_hit(query, keyword));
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
    Some((score, command))
}

fn contains_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

/// Chinese queries have no word spaces. A CJK keyword hits when the query
/// contains it (`请重启` → `重启`), while ASCII keywords stay on nucleo.
fn cjk_keyword_hit(query: &str, keyword: &str) -> bool {
    if !contains_cjk(query) || !contains_cjk(keyword) {
        return false;
    }
    let keyword = keyword.trim().to_lowercase();
    if keyword.chars().count() < 2 {
        return false;
    }
    query.trim().to_lowercase().contains(&keyword)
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

fn command_item(command: &SystemCommand, score: i64) -> SearchItem {
    command_item_for_locale(command, score, crate::preferences::is_zh_display_locale())
}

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
