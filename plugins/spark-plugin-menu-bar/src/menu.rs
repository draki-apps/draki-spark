use serde_json::Value;
use spark_plugin_guest::{ResultItem, action_exec};

use crate::score::{score_menu_command, split_query_terms, truncate_utf8_chars};

const CRUMB: &str = " \u{203A} ";
const MAX_DEPTH: usize = 5;
const MAX_NODES: usize = 800;
const MAX_SEGMENT_CHARS: usize = 56;
const MAX_BREADCRUMB_CHARS: usize = 120;
const MAX_APP_CHARS: usize = 48;

struct Command {
    segments: Vec<String>,
    breadcrumb: String,
    badge: Option<String>,
    path: Vec<usize>,
}

struct Budget {
    nodes: usize,
}

pub(crate) fn results(
    raw: &str,
    query: &str,
    app: &str,
    pid: u32,
    limit: u32,
) -> Result<Vec<ResultItem>, String> {
    let value: Value = serde_json::from_str(raw).map_err(|err| format!("menu json: {err}"))?;
    let root = value.get("root").cloned().unwrap_or_else(|| value.clone());
    let timed_out = value
        .get("timed_out")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let commands = flatten(&root);
    let clean_app = one_line(app);
    if commands.is_empty() {
        if timed_out {
            return Ok(vec![hint(
                "menu-bar:hint:timeout",
                "Menu lookup timed out",
                "The app did not answer within 250ms",
            )]);
        }
        let name = if clean_app.is_empty() {
            "Frontmost app".to_owned()
        } else {
            truncate_utf8_chars(&clean_app, MAX_APP_CHARS)
        };
        return Ok(vec![hint(
            "menu-bar:hint:empty",
            "No menu commands",
            &format!("Nothing runnable was found in {name}"),
        )]);
    }

    let subtitle = if clean_app.is_empty() {
        "Frontmost app".to_owned()
    } else {
        truncate_utf8_chars(&clean_app, MAX_APP_CHARS)
    };
    let terms = split_query_terms(query);
    let browsing = terms.is_empty();

    let mut items = Vec::new();
    for (ordinal, command) in commands.into_iter().enumerate() {
        let score = if browsing {
            10_000 - i64::try_from(ordinal).unwrap_or(9_999)
        } else {
            let Some(matched) = score_menu_command(
                &terms,
                query,
                &command.segments,
                &command.breadcrumb,
                &clean_app,
            ) else {
                continue;
            };
            matched
        };

        let path_json = serde_json::to_string(&command.path).unwrap_or_else(|_| "[]".into());
        let payload = serde_json::json!({ "pid": pid, "path": path_json }).to_string();
        items.push(ResultItem {
            id: format_menu_id(pid, &command.path),
            title: truncate_utf8_chars(&command.breadcrumb, MAX_BREADCRUMB_CHARS),
            subtitle: subtitle.clone(),
            icon_key: "command".into(),
            badge: command.badge,
            path: None,
            preview_text: None,
            autocomplete: None,
            score,
            primary_action: action_exec("press", "Run", payload),
            secondary_actions: Vec::new(),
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
    Ok(items)
}

fn format_menu_id(pid: u32, path: &[usize]) -> String {
    use std::fmt::Write;
    let mut id = String::with_capacity(20 + path.len() * 2);
    let _ = write!(id, "menu-bar:{pid}:");
    for (idx, seg) in path.iter().enumerate() {
        if idx > 0 {
            id.push('.');
        }
        let _ = write!(id, "{seg}");
    }
    id
}

pub(crate) fn decode(payload: &str) -> Option<(u32, String)> {
    let value: Value = serde_json::from_str(payload).ok()?;
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    let path = value.get("path")?.as_str()?.trim();
    let parsed: Vec<usize> = serde_json::from_str(path).ok()?;
    if pid == 0 || parsed.is_empty() || parsed.len() > MAX_DEPTH {
        return None;
    }
    Some((pid, path.to_owned()))
}

pub(crate) fn hint(id: &str, title: &str, subtitle: &str) -> ResultItem {
    ResultItem {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "command".into(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: action_exec("press", "Run", "{}"),
        secondary_actions: Vec::new(),
        control: None,
    }
}

fn flatten(root: &Value) -> Vec<Command> {
    let mut out = Vec::new();
    let mut budget = Budget { nodes: 0 };
    let mut path = Vec::with_capacity(MAX_DEPTH + 1);
    let mut names = Vec::with_capacity(MAX_DEPTH + 1);
    walk(root, 0, &mut path, &mut names, &mut budget, &mut out);
    out
}

fn walk(
    node: &Value,
    depth: usize,
    path: &mut Vec<usize>,
    names: &mut Vec<String>,
    budget: &mut Budget,
    out: &mut Vec<Command>,
) {
    if budget.nodes >= MAX_NODES || depth > MAX_DEPTH {
        return;
    }
    budget.nodes += 1;
    let role = text(node, "role");
    let raw_title = text(node, "title");
    let index = path.last().copied();
    if apple(role, raw_title, index) || separator(node, role, raw_title) {
        return;
    }
    let enabled = node.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    if !enabled && menu_control(role) {
        return;
    }
    let clean_title = truncate_utf8_chars(&one_line(raw_title), MAX_SEGMENT_CHARS);
    let pushed_name = !clean_title.is_empty() && menu_control(role);
    if pushed_name {
        names.push(clean_title.clone());
    }
    if command(node, role, &clean_title) {
        let breadcrumb = names.join(CRUMB);
        out.push(Command {
            segments: names.clone(),
            breadcrumb,
            badge: shortcut(node),
            path: path.clone(),
        });
    }
    if depth < MAX_DEPTH
        && let Some(children) = node.get("children").and_then(Value::as_array)
    {
        for (child_index, child) in children.iter().enumerate() {
            if budget.nodes >= MAX_NODES {
                break;
            }
            path.push(child_index);
            walk(child, depth + 1, path, names, budget, out);
            path.pop();
        }
    }
    if pushed_name {
        names.pop();
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text<'a>(node: &'a Value, key: &str) -> &'a str {
    node.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

fn apple(role: &str, title: &str, index: Option<usize>) -> bool {
    role == "AXMenuBarItem"
        && (title.eq_ignore_ascii_case("apple")
            || title.contains('\u{F8FF}')
            || (index == Some(0) && title.is_empty()))
}

fn separator(node: &Value, role: &str, title: &str) -> bool {
    node.get("separator")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || contains_ascii_ci(role, "separator")
        || (role == "AXMenuItem" && (title.is_empty() || title == "-"))
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    haystack
        .as_bytes()
        .windows(nb.len())
        .any(|w| w.eq_ignore_ascii_case(nb))
}

fn menu_control(role: &str) -> bool {
    role == "AXMenuBarItem" || role == "AXMenuItem"
}

fn command(node: &Value, role: &str, title: &str) -> bool {
    role == "AXMenuItem"
        && node.get("enabled").and_then(Value::as_bool).unwrap_or(true)
        && !title.is_empty()
        && !has_submenu(node)
}

fn has_submenu(node: &Value) -> bool {
    node.get("children")
        .and_then(Value::as_array)
        .is_some_and(|children| {
            children.iter().any(|child| {
                matches!(
                    text(child, "role"),
                    "AXMenu" | "AXMenuItem" | "AXMenuBarItem"
                )
            })
        })
}

fn shortcut(node: &Value) -> Option<String> {
    let key = text(node, "cmd_char");
    if key.is_empty() {
        return None;
    }
    let key = truncate_utf8_chars(&key.to_uppercase(), 8);
    let mods = node
        .get("cmd_modifiers")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut badge = String::new();
    if mods & (1 << 3) == 0 {
        badge.push('\u{2318}');
    }
    if mods & 1 != 0 {
        badge.push('\u{21E7}');
    }
    if mods & 2 != 0 {
        badge.push('\u{2325}');
    }
    if mods & 4 != 0 {
        badge.push('\u{2303}');
    }
    badge.push_str(&key);
    Some(badge)
}
