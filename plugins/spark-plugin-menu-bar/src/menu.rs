use serde_json::Value;
use spark_plugin_guest::{ResultItem, action_exec, fuzzy_score};

const CRUMB: &str = " \u{203A} ";
const MAX_DEPTH: usize = 5;
const MAX_NODES: usize = 800;

struct Command {
    title: String,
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
    if commands.is_empty() {
        if timed_out {
            return Ok(vec![hint(
                "menu-bar:hint:timeout",
                "Menu lookup timed out",
                "The app did not answer within 250ms",
            )]);
        }
        let name = if app.trim().is_empty() {
            "Frontmost app"
        } else {
            app.trim()
        };
        return Ok(vec![hint(
            "menu-bar:hint:empty",
            "No menu commands",
            &format!("Nothing runnable was found in {name}"),
        )]);
    }
    let mut items = Vec::new();
    let subtitle = if app.trim().is_empty() {
        "Frontmost app".to_owned()
    } else {
        app.trim().to_owned()
    };
    for command in commands {
        let Some(score) = fuzzy_score(query, &[&command.breadcrumb, &command.title, app]) else {
            continue;
        };
        let path_json = serde_json::to_string(&command.path).unwrap_or_else(|_| "[]".into());
        let payload = serde_json::json!({ "pid": pid, "path": path_json }).to_string();
        items.push(ResultItem {
            id: format!(
                "menu-bar:{pid}:{}",
                command
                    .path
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(".")
            ),
            title: command.breadcrumb,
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
    walk(root, 0, &[], &[], &mut budget, &mut out);
    out
}

fn walk(
    node: &Value,
    depth: usize,
    path: &[usize],
    names: &[String],
    budget: &mut Budget,
    out: &mut Vec<Command>,
) {
    if budget.nodes >= MAX_NODES || depth > MAX_DEPTH {
        return;
    }
    budget.nodes += 1;
    let role = text(node, "role");
    let title = text(node, "title");
    let index = path.last().copied();
    if apple(role, title, index) || separator(node, role, title) {
        return;
    }
    let enabled = node.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    if !enabled && menu_control(role) {
        return;
    }
    let mut next = names.to_vec();
    if !title.is_empty() && menu_control(role) {
        next.push(title.to_owned());
    }
    if command(node, role, title) {
        out.push(Command {
            title: title.to_owned(),
            breadcrumb: next.join(CRUMB),
            badge: shortcut(node),
            path: path.to_vec(),
        });
    }
    if depth == MAX_DEPTH {
        return;
    }
    let Some(children) = node.get("children").and_then(Value::as_array) else {
        return;
    };
    for (child_index, child) in children.iter().enumerate() {
        if budget.nodes >= MAX_NODES {
            break;
        }
        let mut child_path = path.to_vec();
        child_path.push(child_index);
        walk(child, depth + 1, &child_path, &next, budget, out);
    }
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
        || role.to_ascii_lowercase().contains("separator")
        || (role == "AXMenuItem" && (title.is_empty() || title == "-"))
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
    let key = if key.is_empty() {
        None
    } else {
        Some(key.to_ascii_uppercase())
    };
    let key = key?;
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
