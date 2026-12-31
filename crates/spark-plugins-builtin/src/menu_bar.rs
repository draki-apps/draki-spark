//! Menu Bar Search (`menu`): find and press a command in the frontmost app.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::macos_ax::{self, AxCallError, PlatformAccess, UiNode};
use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "menu-bar",
    name: "Menu Bar Search",
    description: "Find and run menu commands in the frontmost app",
    trigger: "menu",
    icon_key: "command",
    accent_hex: "#8B5CF6",
    category: "System",
    placeholder: "Search frontmost app menu commands...",
    debounce_ms: 40,
};

const CACHE_TTL: Duration = Duration::from_secs(8);
const CRUMB: &str = " \u{203A} ";

/// `kAXMenuItemCmdModifiers` bits. Command is implied unless [`MOD_NO_COMMAND`] is set.
pub(crate) const MOD_SHIFT: i64 = 1 << 0;
pub(crate) const MOD_OPTION: i64 = 1 << 1;
pub(crate) const MOD_CONTROL: i64 = 1 << 2;
pub(crate) const MOD_NO_COMMAND: i64 = 1 << 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuTarget {
    pub pid: i32,
    pub app_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuCommand {
    pub title: String,
    pub breadcrumb: String,
    pub badge: Option<String>,
    pub path: Vec<usize>,
}

struct CacheEntry {
    pid: i32,
    at: Instant,
    commands: Vec<MenuCommand>,
}

pub(crate) struct MenuBarPlugin {
    target: Mutex<Option<MenuTarget>>,
    cache: Mutex<Option<CacheEntry>>,
}

impl MenuBarPlugin {
    pub(crate) fn new() -> Self {
        Self {
            target: Mutex::new(None),
            cache: Mutex::new(None),
        }
    }

    /// Remember the app that was frontmost before Spark's panel appeared.
    pub fn set_target_app(&self, pid: Option<i32>, app_name: Option<String>) {
        let mut target = util::lock(&self.target);
        let mut cache = util::lock(&self.cache);
        match pid {
            Some(pid) if pid > 0 => {
                if target.as_ref().is_none_or(|current| current.pid != pid) {
                    *cache = None;
                }
                *target = Some(MenuTarget {
                    pid,
                    app_name: app_name.unwrap_or_default(),
                });
            }
            _ => {
                *target = None;
                *cache = None;
            }
        }
    }

    pub(crate) fn target_app(&self) -> Option<MenuTarget> {
        util::lock(&self.target).clone()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() || !triggered(ctx) {
            return Vec::new();
        }
        let query = util::search_text(ctx).to_owned();
        let target = match query_gate(macos_ax::platform_access(), self.target_app()) {
            Ok(target) => target,
            Err(items) => return items,
        };
        if let Some(commands) = self.load_cache(target.pid, Instant::now()) {
            return items_from_commands(&commands, &query, &target.app_name, target.pid);
        }
        let pid = target.pid;
        let app_name = target.app_name.clone();
        let collected = util::blocking(cancel, move || macos_ax::collect_menu(pid)).await;
        let Some(collected) = collected else {
            return Vec::new();
        };
        match collected {
            Err(AxCallError::Untrusted) => vec![permission_item()],
            Err(AxCallError::Unsupported) => vec![unsupported_item()],
            Err(AxCallError::Failed(detail)) => {
                vec![hint_item(
                    "menu-bar:hint:failed",
                    "Couldn't read menus",
                    &detail,
                )]
            }
            Ok(tree) => {
                let commands = flatten_menu(&tree.root, FlattenLimits::default());
                if !commands.is_empty() {
                    self.store_cache(pid, commands.clone());
                }
                menu_results(
                    &commands,
                    &query,
                    &app_name,
                    pid,
                    tree.timed_out || tree.hit_node_limit,
                )
            }
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "press" {
            anyhow::bail!("unsupported menu action `{action_id}`");
        }
        let Some((pid, path)) = decode_menu_action(payload) else {
            anyhow::bail!("invalid menu path");
        };
        let pressed = util::blocking(cancel, move || macos_ax::press_menu_path(pid, &path)).await;
        let pressed = pressed.ok_or_else(|| anyhow::anyhow!("cancelled"))?;
        match pressed {
            Ok(title) => Ok(util::outcome(format!("Ran {title}"), true)),
            Err(err) => Err(anyhow::anyhow!(macos_ax::ax_error_message(
                &err,
                "Menu command"
            ))),
        }
    }

    fn store_cache(&self, pid: i32, commands: Vec<MenuCommand>) {
        *util::lock(&self.cache) = Some(CacheEntry {
            pid,
            at: Instant::now(),
            commands,
        });
    }

    fn load_cache(&self, pid: i32, now: Instant) -> Option<Vec<MenuCommand>> {
        let guard = util::lock(&self.cache);
        let entry = guard.as_ref()?;
        if cache_is_fresh(entry.pid, entry.at, pid, now, CACHE_TTL) {
            Some(entry.commands.clone())
        } else {
            None
        }
    }
}

impl BuiltinPlugin for MenuBarPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

fn triggered(ctx: &QueryContext) -> bool {
    util::normalized_trigger(ctx).is_some_and(|trigger| trigger.eq_ignore_ascii_case(META.trigger))
}

pub(crate) fn cache_is_fresh(
    stored_pid: i32,
    stored_at: Instant,
    pid: i32,
    now: Instant,
    ttl: Duration,
) -> bool {
    stored_pid == pid && now.saturating_duration_since(stored_at) < ttl
}

pub(crate) fn query_gate(
    access: PlatformAccess,
    target: Option<MenuTarget>,
) -> Result<MenuTarget, Vec<SearchItem>> {
    if access == PlatformAccess::Unsupported {
        return Err(vec![unsupported_item()]);
    }
    let Some(target) = target else {
        return Err(vec![missing_target_item()]);
    };
    if access == PlatformAccess::Untrusted {
        return Err(vec![permission_item()]);
    }
    Ok(target)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct FlattenLimits {
    pub max_depth: usize,
    pub max_nodes: usize,
}

impl Default for FlattenLimits {
    fn default() -> Self {
        Self {
            max_depth: macos_ax::MENU_MAX_DEPTH,
            max_nodes: macos_ax::MENU_MAX_NODES,
        }
    }
}

pub(crate) fn format_shortcut(
    cmd_char: &str,
    modifiers: i64,
    glyph: i64,
    virtual_key: i64,
) -> Option<String> {
    let key = shortcut_key(cmd_char, glyph, virtual_key)?;
    let mut badge = String::new();
    if modifiers & MOD_NO_COMMAND == 0 {
        badge.push('\u{2318}');
    }
    if modifiers & MOD_SHIFT != 0 {
        badge.push('\u{21E7}');
    }
    if modifiers & MOD_OPTION != 0 {
        badge.push('\u{2325}');
    }
    if modifiers & MOD_CONTROL != 0 {
        badge.push('\u{2303}');
    }
    badge.push_str(&key);
    Some(badge)
}

fn shortcut_key(cmd_char: &str, glyph: i64, virtual_key: i64) -> Option<String> {
    let text = cmd_char.trim();
    if !text.is_empty() {
        return Some(display_key(text));
    }
    if glyph > 0
        && let Some(label) = glyph_label(glyph)
    {
        return Some(label.to_owned());
    }
    if virtual_key >= 0 {
        return virtual_key_label(virtual_key).map(str::to_owned);
    }
    None
}

fn display_key(text: &str) -> String {
    match text {
        " " => "Space".to_owned(),
        "\t" => "\u{21E5}".to_owned(),
        "\n" | "\r" => "\u{21A9}".to_owned(),
        _ => text
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphabetic() {
                    ch.to_ascii_uppercase()
                } else {
                    ch
                }
            })
            .collect(),
    }
}

pub(crate) fn glyph_label(glyph: i64) -> Option<&'static str> {
    match glyph {
        0x02 => Some("\u{21E5}"),
        0x03 => Some("\u{21E4}"),
        0x04 => Some("\u{2324}"),
        0x09 => Some("Space"),
        0x0A => Some("\u{2326}"),
        0x0B..=0x0D => Some("\u{21A9}"),
        0x17 => Some("\u{232B}"),
        0x1B => Some("\u{238B}"),
        0x1C => Some("\u{2327}"),
        0x62 => Some("\u{21DE}"),
        0x63 => Some("\u{21EA}"),
        0x64 => Some("\u{2190}"),
        0x65 => Some("\u{2192}"),
        0x66 => Some("\u{2196}"),
        0x67 => Some("Help"),
        0x68 => Some("\u{2191}"),
        0x69 => Some("\u{2198}"),
        0x6A => Some("\u{2193}"),
        0x6B => Some("\u{21DF}"),
        0x6E => Some("Power"),
        0x6F => Some("F1"),
        0x70 => Some("F2"),
        0x71 => Some("F3"),
        0x72 => Some("F4"),
        0x73 => Some("F5"),
        0x74 => Some("F6"),
        0x75 => Some("F7"),
        0x76 => Some("F8"),
        0x77 => Some("F9"),
        0x78 => Some("F10"),
        0x79 => Some("F11"),
        0x7A => Some("F12"),
        0x87 => Some("F13"),
        0x88 => Some("F14"),
        0x89 => Some("F15"),
        0x8C => Some("\u{23CF}"),
        0x8F => Some("F16"),
        0x90 => Some("F17"),
        0x91 => Some("F18"),
        0x92 => Some("F19"),
        _ => None,
    }
}

fn virtual_key_label(code: i64) -> Option<&'static str> {
    match code {
        0x24 => Some("\u{21A9}"),
        0x30 => Some("\u{21E5}"),
        0x31 => Some("Space"),
        0x33 => Some("\u{232B}"),
        0x35 => Some("\u{238B}"),
        0x73 => Some("\u{2196}"),
        0x74 => Some("\u{21DE}"),
        0x75 => Some("\u{2326}"),
        0x77 => Some("\u{21DF}"),
        0x79 => Some("\u{2198}"),
        0x7B => Some("\u{2190}"),
        0x7C => Some("\u{2192}"),
        0x7D => Some("\u{2193}"),
        0x7E => Some("\u{2191}"),
        _ => None,
    }
}

pub(crate) fn flatten_menu(root: &UiNode, limits: FlattenLimits) -> Vec<MenuCommand> {
    let mut commands = Vec::new();
    let mut state = WalkBudget {
        nodes: 0,
        max_nodes: limits.max_nodes,
    };
    walk_menu(
        root,
        0,
        &[],
        &[],
        limits.max_depth,
        &mut state,
        &mut commands,
    );
    commands
}

struct WalkBudget {
    nodes: usize,
    max_nodes: usize,
}

fn walk_menu(
    node: &UiNode,
    depth: usize,
    path: &[usize],
    names: &[String],
    max_depth: usize,
    state: &mut WalkBudget,
    out: &mut Vec<MenuCommand>,
) {
    if state.nodes >= state.max_nodes || depth > max_depth {
        return;
    }
    state.nodes += 1;
    let index = path.last().copied();
    if is_apple_menu(node, index) || is_separator_node(node) {
        return;
    }
    if !node.enabled && is_menu_control(node) {
        return;
    }
    let mut next_names = names.to_vec();
    if contributes_title(node) {
        next_names.push(node.title.trim().to_owned());
    }
    if is_command(node) {
        out.push(MenuCommand {
            title: node.title.trim().to_owned(),
            breadcrumb: next_names.join(CRUMB),
            badge: format_shortcut(
                &node.cmd_char,
                node.cmd_modifiers,
                node.cmd_glyph,
                node.cmd_virtual_key,
            ),
            path: path.to_vec(),
        });
    }
    if depth == max_depth {
        return;
    }
    for (child_index, child) in node.children.iter().enumerate() {
        if state.nodes >= state.max_nodes {
            break;
        }
        let mut child_path = path.to_vec();
        child_path.push(child_index);
        walk_menu(
            child,
            depth + 1,
            &child_path,
            &next_names,
            max_depth,
            state,
            out,
        );
    }
}

fn is_apple_menu(node: &UiNode, index: Option<usize>) -> bool {
    if node.role != "AXMenuBarItem" {
        return false;
    }
    let title = node.title.trim();
    title.eq_ignore_ascii_case("apple")
        || title.contains('\u{F8FF}')
        || (index == Some(0) && title.is_empty())
}

fn is_separator_node(node: &UiNode) -> bool {
    if node.separator || node.role.to_ascii_lowercase().contains("separator") {
        return true;
    }
    let title = node.title.trim();
    node.role == "AXMenuItem" && (title.is_empty() || title == "-")
}

fn is_menu_control(node: &UiNode) -> bool {
    matches!(node.role.as_str(), "AXMenuBarItem" | "AXMenuItem")
}

fn contributes_title(node: &UiNode) -> bool {
    !node.title.trim().is_empty() && is_menu_control(node)
}

fn is_command(node: &UiNode) -> bool {
    node.role == "AXMenuItem"
        && node.enabled
        && !is_separator_node(node)
        && !node.title.trim().is_empty()
        && !has_submenu(node)
}

fn has_submenu(node: &UiNode) -> bool {
    node.children.iter().any(|child| {
        matches!(
            child.role.as_str(),
            "AXMenu" | "AXMenuItem" | "AXMenuBarItem"
        )
    })
}

#[cfg(test)]
pub(crate) fn node_at<'a>(root: &'a UiNode, path: &[usize]) -> Option<&'a UiNode> {
    let mut node = root;
    for index in path {
        node = node.children.get(*index)?;
    }
    Some(node)
}

pub(crate) fn menu_results(
    commands: &[MenuCommand],
    query: &str,
    app_name: &str,
    pid: i32,
    timed_out: bool,
) -> Vec<SearchItem> {
    if commands.is_empty() {
        if timed_out {
            return vec![hint_item(
                "menu-bar:hint:timeout",
                "Menu lookup timed out",
                "The app did not answer within 250ms",
            )];
        }
        let name = display_app(app_name);
        return vec![hint_item(
            "menu-bar:hint:empty",
            "No menu commands",
            &format!("Nothing runnable was found in {name}"),
        )];
    }
    items_from_commands(commands, query, app_name, pid)
}

pub(crate) fn items_from_commands(
    commands: &[MenuCommand],
    query: &str,
    app_name: &str,
    pid: i32,
) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let subtitle = display_app(app_name);
    let mut items = Vec::new();
    for command in commands {
        let Some(score) = scorer.score(&[
            command.breadcrumb.as_str(),
            command.title.as_str(),
            app_name,
        ]) else {
            continue;
        };
        let path_key = command
            .path
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(".");
        items.push(util::draft_item(ItemDraft {
            id: format!("menu-bar:{pid}:{path_key}"),
            title: command.breadcrumb.clone(),
            subtitle: subtitle.clone(),
            kind: ItemKind::SystemCommand,
            icon_key: META.icon_key.to_owned(),
            path: None,
            preview_text: None,
            badge: command.badge.clone(),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: META.id.to_owned(),
                action_id: "press".to_owned(),
                payload: encode_menu_action(pid, &command.path),
            },
            secondary: Vec::new(),
        }));
    }
    util::sort_items(&mut items);
    items
}

fn display_app(app_name: &str) -> String {
    let trimmed = app_name.trim();
    if trimmed.is_empty() {
        "Frontmost app".to_owned()
    } else {
        trimmed.to_owned()
    }
}

pub(crate) fn encode_menu_action(pid: i32, path: &[usize]) -> String {
    let path = path
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join(".");
    format!("{pid}:{path}")
}

pub(crate) fn decode_menu_action(payload: &str) -> Option<(i32, Vec<usize>)> {
    let (pid, path) = payload.trim().split_once(':')?;
    let pid: i32 = pid.parse().ok()?;
    if pid <= 0 || path.is_empty() {
        return None;
    }
    let mut indices = Vec::new();
    for part in path.split('.') {
        indices.push(part.parse().ok()?);
    }
    if indices.is_empty() {
        None
    } else {
        Some((pid, indices))
    }
}

fn permission_item() -> SearchItem {
    macos_ax::accessibility_permission_item(
        META.id,
        META.icon_key,
        "Allow Spark in System Settings → Privacy & Security → Accessibility",
    )
}

fn unsupported_item() -> SearchItem {
    hint_item(
        "menu-bar:hint:platform",
        "Menu Bar Search requires macOS",
        "Reading another app's menu bar is unavailable on this platform",
    )
}

fn missing_target_item() -> SearchItem {
    hint_item(
        "menu-bar:hint:target",
        "No frontmost app captured",
        "Summon Spark with the hotkey so the previous app can be searched",
    )
}

fn hint_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::SystemCommand,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::CopyText {
            text: title.to_owned(),
        },
        secondary: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(title: &str) -> UiNode {
        UiNode::new("AXMenuItem", title)
    }

    fn with_shortcut(mut node: UiNode, cmd: &str, modifiers: i64) -> UiNode {
        node.cmd_char = cmd.to_owned();
        node.cmd_modifiers = modifiers;
        node
    }

    fn sample_menu() -> UiNode {
        let mut apple_menu = UiNode::new("AXMenu", "");
        apple_menu.children = vec![item("About This Mac")];
        let mut apple = UiNode::new("AXMenuBarItem", "\u{F8FF}");
        apple.children = vec![apple_menu];

        let mut export_menu = UiNode::new("AXMenu", "");
        let mut pdf = with_shortcut(item("Export as PDF\u{2026}"), "e", MOD_SHIFT);
        pdf.cmd_glyph = 0;
        let mut png = item("Export as PNG");
        png.enabled = false;
        export_menu.children = vec![pdf, png];
        let mut export = item("Export");
        export.children = vec![export_menu];

        let mut file_menu = UiNode::new("AXMenu", "");
        let mut separator = item("");
        separator.separator = true;
        file_menu.children = vec![
            with_shortcut(item("New Window"), "n", 0),
            separator,
            export,
            with_shortcut(item("Close"), "w", 0),
        ];
        let mut file = UiNode::new("AXMenuBarItem", "File");
        file.children = vec![file_menu];

        let mut edit_menu = UiNode::new("AXMenu", "");
        edit_menu.children = vec![with_shortcut(item("Copy"), "c", 0)];
        let mut edit = UiNode::new("AXMenuBarItem", "Edit");
        edit.children = vec![edit_menu];

        let mut bar = UiNode::new("AXMenuBar", "");
        bar.children = vec![apple, file, edit];
        bar
    }

    #[test]
    fn shortcuts_render_command_shift_option_and_control() {
        assert_eq!(
            format_shortcut("e", MOD_SHIFT, 0, -1).as_deref(),
            Some("\u{2318}\u{21E7}E")
        );
        assert_eq!(format_shortcut("c", 0, 0, -1).as_deref(), Some("\u{2318}C"));
        assert_eq!(
            format_shortcut("c", MOD_NO_COMMAND | MOD_CONTROL, 0, -1).as_deref(),
            Some("\u{2303}C")
        );
        assert_eq!(
            format_shortcut("", MOD_SHIFT, 0x1B, -1).as_deref(),
            Some("\u{2318}\u{21E7}\u{238B}")
        );
        assert_eq!(
            format_shortcut("", MOD_NO_COMMAND, 0x6F, -1).as_deref(),
            Some("F1")
        );
        assert_eq!(
            format_shortcut("p", MOD_SHIFT | MOD_OPTION | MOD_CONTROL, 0, -1).as_deref(),
            Some("\u{2318}\u{21E7}\u{2325}\u{2303}P")
        );
        assert_eq!(format_shortcut("", 0, 0, -1), None);
        assert_eq!(glyph_label(0x64), Some("\u{2190}"));
        assert_eq!(glyph_label(0x68), Some("\u{2191}"));
        assert_eq!(glyph_label(0x6A), Some("\u{2193}"));
        assert_eq!(MOD_SHIFT, 1);
        assert_eq!(MOD_OPTION, 2);
        assert_eq!(MOD_CONTROL, 4);
        assert_eq!(MOD_NO_COMMAND, 8);
    }

    #[test]
    fn flattens_breadcrumbs_and_skips_apple_disabled_and_separators() {
        let tree = sample_menu();
        let commands = flatten_menu(&tree, FlattenLimits::default());
        let crumbs: Vec<_> = commands
            .iter()
            .map(|command| command.breadcrumb.as_str())
            .collect();
        assert_eq!(
            crumbs,
            [
                "File \u{203A} New Window",
                "File \u{203A} Export \u{203A} Export as PDF\u{2026}",
                "File \u{203A} Close",
                "Edit \u{203A} Copy",
            ]
        );
        let pdf = commands
            .iter()
            .find(|command| command.title == "Export as PDF\u{2026}")
            .unwrap();
        assert_eq!(pdf.path, vec![1, 0, 2, 0, 0]);
        assert_eq!(pdf.badge.as_deref(), Some("\u{2318}\u{21E7}E"));
        assert_eq!(node_at(&tree, &pdf.path).unwrap().title, pdf.title);
        assert!(
            commands
                .iter()
                .all(|command| !command.breadcrumb.contains("About This Mac"))
        );
        assert!(
            commands
                .iter()
                .all(|command| command.title != "Export as PNG")
        );
        assert!(commands.iter().all(|command| command.title != "Export"));

        let shallow = flatten_menu(
            &tree,
            FlattenLimits {
                max_depth: 4,
                max_nodes: 800,
            },
        );
        assert!(
            shallow
                .iter()
                .all(|command| command.title != "Export as PDF\u{2026}")
        );
        assert!(shallow.iter().any(|command| command.title == "New Window"));
    }

    #[test]
    fn node_cap_stops_and_search_hits_the_pdf_command() {
        let mut bar = UiNode::new("AXMenuBar", "");
        for index in 0..12 {
            let mut menu = UiNode::new("AXMenu", "");
            menu.children = vec![item(&format!("Item {index}"))];
            let mut top = UiNode::new("AXMenuBarItem", &format!("Menu {index}"));
            top.children = vec![menu];
            bar.children.push(top);
        }
        let limited = flatten_menu(
            &bar,
            FlattenLimits {
                max_depth: 5,
                max_nodes: 4,
            },
        );
        let full = flatten_menu(&bar, FlattenLimits::default());
        assert!(limited.len() < full.len());
        assert!(limited.len() <= 2);

        let commands = flatten_menu(&sample_menu(), FlattenLimits::default());
        let hits = items_from_commands(&commands, "pdf", "Code", 55);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].title,
            "File \u{203A} Export \u{203A} Export as PDF\u{2026}"
        );
        assert_eq!(hits[0].subtitle, "Code");
        assert_eq!(hits[0].badge.as_deref(), Some("\u{2318}\u{21E7}E"));
        assert_eq!(
            decode_menu_action(match &hits[0].primary_action {
                ItemAction::ExecutePlugin {
                    payload, action_id, ..
                } => {
                    assert_eq!(action_id, "press");
                    payload
                }
                other => panic!("unexpected {other:?}"),
            }),
            Some((55, vec![1, 0, 2, 0, 0]))
        );
        assert!(items_from_commands(&commands, "zzzz-nope", "Code", 55).is_empty());
        let empty = menu_results(&[], "", "Code", 55, false);
        assert_eq!(empty[0].title, "No menu commands");
        let timed = menu_results(&[], "", "Code", 55, true);
        assert_eq!(timed[0].title, "Menu lookup timed out");
    }

    #[test]
    fn cache_ttl_and_target_injection() {
        let plugin = MenuBarPlugin::new();
        assert!(plugin.target_app().is_none());
        plugin.set_target_app(Some(42), Some("Code".to_owned()));
        assert_eq!(
            plugin.target_app(),
            Some(MenuTarget {
                pid: 42,
                app_name: "Code".to_owned(),
            })
        );
        let stored = Instant::now();
        assert!(cache_is_fresh(42, stored, 42, stored, CACHE_TTL));
        assert!(cache_is_fresh(
            42,
            stored,
            42,
            stored + Duration::from_secs(7),
            CACHE_TTL
        ));
        assert!(!cache_is_fresh(
            42,
            stored,
            42,
            stored + CACHE_TTL,
            CACHE_TTL
        ));
        assert!(!cache_is_fresh(42, stored, 7, stored, CACHE_TTL));

        plugin.store_cache(
            42,
            vec![MenuCommand {
                title: "Copy".to_owned(),
                breadcrumb: "Edit \u{203A} Copy".to_owned(),
                badge: Some("\u{2318}C".to_owned()),
                path: vec![2, 0, 0],
            }],
        );
        assert!(plugin.load_cache(42, Instant::now()).is_some());
        plugin.set_target_app(Some(99), Some("Safari".to_owned()));
        assert!(plugin.load_cache(42, Instant::now()).is_none());
        plugin.set_target_app(None, None);
        assert!(plugin.target_app().is_none());
        plugin.set_target_app(Some(0), Some("Nope".to_owned()));
        assert!(plugin.target_app().is_none());
        assert!(decode_menu_action("0:1.2").is_none());
        assert!(decode_menu_action("4:").is_none());
    }

    #[test]
    fn gates_cover_permission_platform_and_missing_app() {
        let missing = query_gate(PlatformAccess::Ready, None).unwrap_err();
        assert_eq!(missing[0].title, "No frontmost app captured");
        let guide = query_gate(
            PlatformAccess::Untrusted,
            Some(MenuTarget {
                pid: 4,
                app_name: "Code".to_owned(),
            }),
        )
        .unwrap_err();
        assert_eq!(guide[0].title, "Grant Accessibility Permission");
        match &guide[0].primary_action {
            ItemAction::OpenUrl { url } => assert_eq!(url, macos_ax::ACCESSIBILITY_SETTINGS_URL),
            other => panic!("unexpected {other:?}"),
        }
        let platform = query_gate(PlatformAccess::Unsupported, None).unwrap_err();
        assert_eq!(platform[0].title, "Menu Bar Search requires macOS");
        assert!(
            query_gate(
                PlatformAccess::Ready,
                Some(MenuTarget {
                    pid: 4,
                    app_name: "Code".to_owned(),
                })
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn query_without_a_target_does_not_touch_menus() {
        let plugin = MenuBarPlugin::new();
        let cancel = CancellationToken::new();
        let items = plugin.run_query(&ctx("menu", ""), &cancel).await;
        assert_eq!(items.len(), 1);
        assert!(
            items[0].title == "No frontmost app captured"
                || items[0].title == "Menu Bar Search requires macOS"
        );
        let ignored = plugin.run_query(&ctx("", "copy"), &cancel).await;
        assert!(ignored.is_empty());
        let err = plugin
            .run_execute("press", "nope", &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("invalid menu path"));
        let err = plugin
            .run_execute("copy", "4:1.0", &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported menu action"));
    }

    #[test]
    fn metadata_matches_the_menu_search_contract() {
        assert_eq!(META.id, "menu-bar");
        assert_eq!(META.trigger, "menu");
        assert_eq!(META.icon_key, "command");
        assert_eq!(META.accent_hex, "#8B5CF6");
        assert_eq!(META.category, "System");
        assert_eq!(META.placeholder, "Search frontmost app menu commands...");
        assert_eq!(META.debounce_ms, 40);
    }

    fn ctx(trigger: &str, terms: &str) -> QueryContext {
        QueryContext {
            generation: 1,
            raw_query: if terms.is_empty() {
                trigger.to_owned()
            } else {
                format!("{trigger} {terms}")
            },
            trigger: if trigger.is_empty() {
                None
            } else {
                Some(trigger.to_owned())
            },
            terms: terms.to_owned(),
            limit: 50,
        }
    }
}
