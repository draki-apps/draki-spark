//! Cross-platform BDD fixture adapters for Accessibility windows, displays, and menus.

use std::collections::HashMap;

use spark_core::bdd_fixture::{FixtureMenuItem, FixtureWindow};
use spark_plugin_sdk::macos_ax::{MenuCollect, UiNode};

use crate::types::{AxRect, DisplayInfo, ScreenRect};
use crate::windows::WindowInfo;

pub(crate) fn windows_to_info(windows: Vec<FixtureWindow>) -> Vec<WindowInfo> {
    let mut per_pid: HashMap<i32, usize> = HashMap::new();
    windows
        .into_iter()
        .map(|window| {
            let ax_index = {
                let slot = per_pid.entry(window.pid).or_insert(0);
                let current = *slot;
                *slot += 1;
                current
            };
            WindowInfo {
                app_name: window.app_name,
                title: window.title,
                pid: window.pid,
                bundle_id: window.bundle_id,
                window_id: window.window_id,
                ax_index,
                minimized: window.minimized,
            }
        })
        .collect()
}

pub(crate) fn default_displays() -> Vec<DisplayInfo> {
    vec![DisplayInfo {
        id: 1,
        primary: true,
        scale: 2.0,
        frame: ScreenRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        visible_frame: ScreenRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1055.0,
        },
        visible_ax: AxRect {
            x: 0.0,
            y: 25.0,
            width: 1920.0,
            height: 1055.0,
        },
    }]
}

pub(crate) fn rect_from_array(raw: [f64; 4]) -> AxRect {
    AxRect {
        x: raw[0],
        y: raw[1],
        width: raw[2],
        height: raw[3],
    }
}

pub(crate) fn rect_to_array(rect: AxRect) -> [f64; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

/// Synthesizes a macOS-compatible `AXMenuBar` tree from flat [`FixtureMenuItem`] paths.
pub(crate) fn build_menu_collect(items: &[FixtureMenuItem]) -> MenuCollect {
    let mut root = UiNode::new("AXMenuBar", "");
    for item in items {
        let segments: Vec<&str> = item
            .path
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|segment| !segment.is_empty())
            .collect();
        if segments.is_empty() {
            continue;
        }
        insert_menu_path(&mut root, &segments, item);
    }
    MenuCollect {
        root,
        timed_out: false,
        hit_node_limit: false,
    }
}

/// Resolves an index path against a fixture menu tree and returns `(leaf_title, breadcrumb_path)`.
pub(crate) fn resolve_menu_target(
    root: &UiNode,
    path: &[usize],
) -> Result<(String, Vec<String>), String> {
    let mut current = root;
    let mut titles = Vec::with_capacity(path.len());
    for &index in path {
        let Some(child) = current.children.get(index) else {
            return Err("that menu item is no longer available".to_owned());
        };
        if !child.enabled {
            return Err("that menu item is disabled".to_owned());
        }
        if !child.title.trim().is_empty() {
            titles.push(child.title.trim().to_owned());
        }
        current = child;
    }
    let title = if current.title.trim().is_empty() {
        "menu command".to_owned()
    } else {
        current.title.trim().to_owned()
    };
    Ok((title, titles))
}

fn insert_menu_path(root: &mut UiNode, segments: &[&str], item: &FixtureMenuItem) {
    let mut cursor = root;
    let last_idx = segments.len() - 1;
    for (depth, &segment) in segments.iter().enumerate() {
        let role = if depth == 0 {
            "AXMenuBarItem"
        } else {
            "AXMenuItem"
        };
        let pos = cursor
            .children
            .iter()
            .position(|child| child.role == role && child.title == segment);
        let child_idx = match pos {
            Some(existing) => existing,
            None => {
                cursor.children.push(UiNode::new(role, segment));
                cursor.children.len() - 1
            }
        };
        cursor = &mut cursor.children[child_idx];
        if depth == last_idx {
            cursor.enabled = item.enabled;
            if let Some(shortcut) = item.shortcut.as_deref() {
                let (cmd_char, cmd_modifiers) = parse_shortcut(shortcut);
                cursor.cmd_char = cmd_char;
                cursor.cmd_modifiers = cmd_modifiers;
            }
        }
    }
}

fn parse_shortcut(raw: &str) -> (String, i64) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), 0);
    }
    let mut has_cmd = false;
    let mut mods: i64 = 0;
    let mut key = String::new();

    if trimmed.contains('+') {
        for part in trimmed.split('+') {
            let token = part.trim();
            match token.to_ascii_lowercase().as_str() {
                "cmd" | "command" | "meta" | "⌘" => has_cmd = true,
                "shift" | "⇧" => mods |= 1,
                "opt" | "option" | "alt" | "⌥" => mods |= 2,
                "ctrl" | "control" | "⌃" => mods |= 4,
                "" => {}
                _ => key = token.to_ascii_uppercase(),
            }
        }
    } else {
        for ch in trimmed.chars() {
            match ch {
                '\u{2318}' => has_cmd = true,
                '\u{21E7}' => mods |= 1,
                '\u{2325}' => mods |= 2,
                '\u{2303}' => mods |= 4,
                other if !other.is_whitespace() => key.push(other.to_ascii_uppercase()),
                _ => {}
            }
        }
    }
    if key.is_empty() {
        return (String::new(), 0);
    }
    if !has_cmd {
        mods |= 1 << 3;
    }
    (key, mods)
}
