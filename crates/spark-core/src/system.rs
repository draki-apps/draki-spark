//! Local system commands: lock, power, settings, theme, and index reload.

use std::process::{Command, Stdio};

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::model::{ItemAction, ItemKind, SearchItem};

struct SystemCommand {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    keywords: &'static [&'static str],
    icon_key: &'static str,
}

const COMMANDS: &[SystemCommand] = &[
    SystemCommand {
        id: "lock",
        title: "Lock Screen",
        subtitle: "Lock this computer",
        keywords: &[
            "lock",
            "screen",
            "锁屏",
            "锁定屏幕",
            "锁定",
            "锁住屏幕",
            "suoping",
        ],
        icon_key: "lock",
    },
    SystemCommand {
        id: "sleep",
        title: "Sleep",
        subtitle: "Put the computer to sleep",
        keywords: &["sleep", "睡眠", "休眠", "睡觉", "shuimian", "xiumian"],
        icon_key: "sleep",
    },
    SystemCommand {
        id: "sleepdisplays",
        title: "Sleep Displays",
        subtitle: "Turn the displays off",
        keywords: &[
            "sleep",
            "display",
            "displays",
            "关闭显示器",
            "显示器休眠",
            "熄屏",
            "关闭屏幕",
        ],
        icon_key: "display",
    },
    SystemCommand {
        id: "emptytrash",
        title: "Empty Trash",
        subtitle: "Delete items in the trash",
        keywords: &[
            "trash",
            "empty",
            "bin",
            "清倒废纸篓",
            "清空废纸篓",
            "清空垃圾桶",
            "废纸篓",
            "垃圾桶",
            "feizhilou",
            "lajitong",
        ],
        icon_key: "trash",
    },
    SystemCommand {
        id: "restart",
        title: "Restart",
        subtitle: "Restart the computer",
        keywords: &[
            "restart",
            "reboot",
            "重新启动",
            "重启",
            "重新开机",
            "chongqi",
        ],
        icon_key: "restart",
    },
    SystemCommand {
        id: "shutdown",
        title: "Shutdown",
        subtitle: "Shut the computer down",
        keywords: &[
            "shutdown",
            "poweroff",
            "power",
            "关机",
            "关闭电脑",
            "关掉电脑",
            "guanji",
        ],
        icon_key: "power",
    },
    SystemCommand {
        id: "settings",
        title: "System Settings",
        subtitle: "Open system settings",
        keywords: &[
            "settings",
            "preferences",
            "prefs",
            "系统设置",
            "偏好设置",
            "系统偏好设置",
            "设置",
            "shezhi",
            "xitongshezhi",
        ],
        icon_key: "settings",
    },
    SystemCommand {
        id: "theme",
        title: "Toggle Theme",
        subtitle: "Toggle light and dark appearance",
        keywords: &[
            "theme",
            "dark",
            "light",
            "appearance",
            "切换深色模式",
            "深色模式",
            "暗黑模式",
            "夜间模式",
            "浅色模式",
            "切换主题",
            "外观",
            "主题",
            "shensemoshi",
        ],
        icon_key: "theme",
    },
    SystemCommand {
        id: "reload",
        title: "Reload App Index",
        subtitle: "Rescan installed applications",
        keywords: &["reload", "apps", "index"],
        icon_key: "refresh",
    },
];

/// Fuzzy-matches built-in system commands by title, id, and keywords.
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
/// `reload` does not spawn a process. Unknown ids return an error.
pub fn execute_system_command(command_id: &str) -> anyhow::Result<String> {
    let command_id = command_id.trim().to_ascii_lowercase();
    if command_id == "reload" {
        return Ok("Reloading application index".to_string());
    }
    let argv = command_argv(&command_id)
        .ok_or_else(|| anyhow::anyhow!("unknown system command `{command_id}`"))?;
    spawn_detached(argv)?;
    Ok(success_message(&command_id).to_string())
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
    let mut best: Option<u32> = None;
    consider_field(command.title, pattern, matcher, buffer, &mut best);
    consider_field(command.id, pattern, matcher, buffer, &mut best);
    for keyword in command.keywords {
        consider_field(keyword, pattern, matcher, buffer, &mut best);
    }
    let id_exact = command.id.eq_ignore_ascii_case(query);
    let title_exact = command.title.eq_ignore_ascii_case(query);
    let keyword_exact = command
        .keywords
        .iter()
        .any(|keyword| keyword.eq_ignore_ascii_case(query));
    let keyword_cjk = command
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
    let keyword = keyword.trim().to_ascii_lowercase();
    if keyword.chars().count() < 2 {
        return false;
    }
    query.trim().to_ascii_lowercase().contains(&keyword)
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
    SearchItem {
        id: format!("system:{}", command.id),
        title: command.title.to_string(),
        subtitle: command.subtitle.to_string(),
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

fn command_argv(id: &str) -> Option<&'static [&'static str]> {
    if cfg!(target_os = "macos") {
        macos_argv(id)
    } else {
        linux_argv(id)
    }
}

fn macos_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "sleep" => &["pmset", "sleepnow"],
        "sleepdisplays" => &["pmset", "displaysleepnow"],
        "lock" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to keystroke \"q\" using {control down, command down}",
        ],
        "emptytrash" => &[
            "osascript",
            "-e",
            "tell application \"Finder\" to empty trash",
        ],
        "restart" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to restart",
        ],
        "shutdown" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to shut down",
        ],
        "settings" => &["open", "x-apple.systempreferences:"],
        "theme" => &[
            "osascript",
            "-e",
            "tell application \"System Events\" to tell appearance preferences to set dark mode to not dark mode",
        ],
        _ => return None,
    };
    Some(argv)
}

fn linux_argv(id: &str) -> Option<&'static [&'static str]> {
    let argv: &[&str] = match id {
        "lock" => &["xdg-screensaver", "lock"],
        "sleep" => &["systemctl", "suspend"],
        "sleepdisplays" => &["xset", "dpms", "force", "off"],
        "emptytrash" => &["gio", "trash", "--empty"],
        "restart" => &["systemctl", "reboot"],
        "shutdown" => &["systemctl", "poweroff"],
        "settings" => &["xdg-open", "settings://"],
        "theme" => &[
            "gsettings",
            "set",
            "org.gnome.desktop.interface",
            "color-scheme",
            "prefer-dark",
        ],
        _ => return None,
    };
    Some(argv)
}

fn success_message(id: &str) -> &'static str {
    match id {
        "lock" => "Locking screen",
        "sleep" => "Sleeping",
        "sleepdisplays" => "Sleeping displays",
        "emptytrash" => "Emptying trash",
        "restart" => "Restarting",
        "shutdown" => "Shutting down",
        "settings" => "Opening system settings",
        "theme" => "Toggling theme",
        _ => "Done",
    }
}

fn spawn_detached(argv: &[&str]) -> anyhow::Result<()> {
    let Some((program, args)) = argv.split_first() else {
        return Err(anyhow::anyhow!("system command is missing a program"));
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let _ = command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|err| anyhow::anyhow!("failed to spawn {program}: {err}"))?;
    match std::thread::Builder::new()
        .name("spark-system".to_string())
        .spawn(move || {
            let _ = child.wait();
        }) {
        Ok(_) => Ok(()),
        Err(err) => Err(anyhow::anyhow!("failed to detach system command: {err}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_outranks_sleep_displays_and_keywords_match() {
        let items = search_system_commands("sleep", 10);
        assert!(items.len() >= 2);
        assert_eq!(items[0].title, "Sleep");
        let displays = items
            .iter()
            .find(|item| item.title == "Sleep Displays")
            .unwrap();
        assert!(items[0].score > displays.score);
        match &items[0].primary_action {
            ItemAction::RunSystemCommand { command_id } => assert_eq!(command_id, "sleep"),
            other => panic!("unexpected action {other:?}"),
        }

        let trash = search_system_commands("trash", 5);
        assert_eq!(trash[0].title, "Empty Trash");
        let display = search_system_commands("display", 5);
        assert!(display.iter().any(|item| item.title == "Sleep Displays"));

        assert_eq!(search_system_commands("锁屏", 5)[0].title, "Lock Screen");
        assert_eq!(search_system_commands("重启", 5)[0].title, "Restart");
        assert_eq!(search_system_commands("重新启动", 5)[0].title, "Restart");
        assert_eq!(
            search_system_commands("清倒废纸篓", 5)[0].title,
            "Empty Trash"
        );
        assert_eq!(
            search_system_commands("清空垃圾桶", 5)[0].title,
            "Empty Trash"
        );
        assert_eq!(search_system_commands("关机", 5)[0].title, "Shutdown");
        assert_eq!(
            search_system_commands("系统设置", 5)[0].title,
            "System Settings"
        );
        assert_eq!(
            search_system_commands("偏好设置", 5)[0].title,
            "System Settings"
        );
        assert_eq!(
            search_system_commands("深色模式", 5)[0].title,
            "Toggle Theme"
        );
        assert_eq!(
            search_system_commands("暗黑模式", 5)[0].title,
            "Toggle Theme"
        );
        assert_eq!(search_system_commands("睡眠", 5)[0].title, "Sleep");
        let surrounded = search_system_commands("请重启电脑", 5);
        assert_eq!(surrounded[0].title, "Restart");
    }

    #[test]
    fn uppercase_exact_id_still_matches_and_limits_apply() {
        let items = search_system_commands("SLEEP", 5);
        assert_eq!(items[0].title, "Sleep");
        assert!(items[0].score >= 20_000);
        assert!(search_system_commands("   ", 5).is_empty());
        assert!(search_system_commands("lock", 0).is_empty());
        assert_eq!(search_system_commands("lock", 1).len(), 1);
        assert_eq!(items[0].kind, ItemKind::SystemCommand);
    }

    #[test]
    fn reload_is_local_and_unknown_commands_fail() {
        assert_eq!(
            execute_system_command(" reload ").unwrap(),
            "Reloading application index"
        );
        assert!(execute_system_command(" Reload ").is_ok());
        assert!(execute_system_command("nope").is_err());
    }

    #[test]
    fn command_tables_cover_macos_and_linux_without_spawning() {
        assert_eq!(macos_argv("sleep"), Some(&["pmset", "sleepnow"][..]));
        assert_eq!(
            macos_argv("sleepdisplays"),
            Some(&["pmset", "displaysleepnow"][..])
        );
        let lock = macos_argv("lock").unwrap().join(" ");
        assert!(lock.contains("keystroke"));
        assert!(lock.contains("control down"));
        assert!(lock.contains("command down"));
        assert_eq!(
            macos_argv("emptytrash"),
            Some(
                &[
                    "osascript",
                    "-e",
                    "tell application \"Finder\" to empty trash"
                ][..]
            )
        );
        assert!(macos_argv("restart").unwrap().join(" ").contains("restart"));
        assert!(
            macos_argv("shutdown")
                .unwrap()
                .join(" ")
                .contains("shut down")
        );
        assert_eq!(
            macos_argv("settings"),
            Some(&["open", "x-apple.systempreferences:"][..])
        );
        assert!(
            macos_argv("theme")
                .unwrap()
                .join(" ")
                .contains("dark mode to not dark mode")
        );
        assert!(macos_argv("reload").is_none());

        assert_eq!(linux_argv("lock"), Some(&["xdg-screensaver", "lock"][..]));
        assert_eq!(linux_argv("sleep"), Some(&["systemctl", "suspend"][..]));
        assert_eq!(
            linux_argv("sleepdisplays"),
            Some(&["xset", "dpms", "force", "off"][..])
        );
        assert_eq!(
            linux_argv("emptytrash"),
            Some(&["gio", "trash", "--empty"][..])
        );
        assert_eq!(linux_argv("restart"), Some(&["systemctl", "reboot"][..]));
        assert_eq!(linux_argv("shutdown"), Some(&["systemctl", "poweroff"][..]));
        assert_eq!(
            linux_argv("settings"),
            Some(&["xdg-open", "settings://"][..])
        );
        assert_eq!(
            linux_argv("theme"),
            Some(
                &[
                    "gsettings",
                    "set",
                    "org.gnome.desktop.interface",
                    "color-scheme",
                    "prefer-dark",
                ][..]
            )
        );
        assert!(linux_argv("reload").is_none());
        assert!(command_argv("reload").is_none());
        for command in COMMANDS {
            if command.id == "reload" {
                continue;
            }
            assert!(macos_argv(command.id).is_some(), "{}", command.id);
            assert!(linux_argv(command.id).is_some(), "{}", command.id);
        }
    }
}
