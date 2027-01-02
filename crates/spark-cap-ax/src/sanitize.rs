//! Shared bounds, panic-free UTF-8/CJK string truncation, and menu tree clamping.

use spark_plugin_sdk::macos_ax::{MENU_MAX_DEPTH, MENU_MAX_NODES, MenuCollect, UiNode};

pub const MAX_AX_TITLE_CHARS: usize = 512;
pub const MAX_AX_APP_NAME_CHARS: usize = 256;
pub const MAX_AX_BUNDLE_ID_CHARS: usize = 256;
pub const MAX_AX_ROLE_CHARS: usize = 64;
pub const MAX_AX_CMD_CHARS: usize = 16;
pub const MAX_LISTED_WINDOWS: usize = 256;
pub const MAX_CANDIDATE_APPS: usize = 128;
pub const MAX_CG_RECORDS: usize = 1_024;
pub const MAX_DISPLAYS: usize = 32;
pub const MAX_MENU_CHILDREN_PER_NODE: usize = 256;
pub const MAX_MENU_PATH_JSON_BYTES: usize = 1_024;
pub const MAX_MENU_CHILD_INDEX: usize = 400;

/// Sanitizes an extracted Accessibility/window string into a single-line, control-free
/// UTF-8 string capped strictly at `max_chars` Unicode scalar values (never panics on
/// multi-byte CJK or emoji boundaries, and strips all NUL / C0 / C1 control characters).
pub fn sanitize_ax_text(raw: &str, max_chars: usize) -> String {
    if max_chars == 0 || raw.is_empty() {
        return String::new();
    }
    let trimmed = raw.trim_matches(|ch: char| ch.is_whitespace() || ch.is_control());
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(trimmed.len().min(max_chars.saturating_mul(4)));
    let mut count = 0usize;
    let mut prev_space = false;
    for ch in trimmed.chars() {
        if count >= max_chars {
            break;
        }
        if ch == '\0' {
            continue;
        }
        if ch == '\n' || ch == '\r' || ch == '\t' {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                count += 1;
                prev_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        prev_space = ch == ' ';
        out.push(ch);
        count += 1;
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Extracts only the final filename component of an executable path (e.g. from
/// `/proc/<pid>/exe` or Win32 `QueryFullProcessImageNameW`) so user filesystem paths
/// never leak into `WindowInfo::bundle_id`, while preserving browser/app matching.
pub fn safe_exe_filename(path_or_id: &str) -> String {
    let trimmed = path_or_id
        .trim_matches(|ch: char| ch.is_whitespace() || ch.is_control())
        .trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return String::new();
    }
    let base = if trimmed.contains(['/', '\\']) {
        trimmed
            .rsplit(['/', '\\'])
            .find(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
            .unwrap_or("")
    } else {
        trimmed
    };
    let base = base.strip_suffix(" (deleted)").unwrap_or(base);
    sanitize_ax_text(base, MAX_AX_BUNDLE_ID_CHARS)
}

/// Clamps a [`MenuCollect`] tree to [`MENU_MAX_DEPTH`], [`MENU_MAX_NODES`],
/// [`MAX_MENU_CHILDREN_PER_NODE`], and per-field character limits.
pub fn bound_menu_collect(collect: MenuCollect) -> MenuCollect {
    let mut nodes_seen = 0usize;
    let mut hit_limit = collect.hit_node_limit;
    let root = clamp_ui_node(collect.root, 0, &mut nodes_seen, &mut hit_limit);
    MenuCollect {
        root,
        timed_out: collect.timed_out,
        hit_node_limit: hit_limit,
    }
}

fn clamp_ui_node(
    node: UiNode,
    depth: usize,
    nodes_seen: &mut usize,
    hit_limit: &mut bool,
) -> UiNode {
    *nodes_seen = nodes_seen.saturating_add(1);
    let role = sanitize_ax_text(&node.role, MAX_AX_ROLE_CHARS);
    let title = sanitize_ax_text(&node.title, MAX_AX_TITLE_CHARS);
    let cmd_char = sanitize_ax_text(&node.cmd_char, MAX_AX_CMD_CHARS);

    let mut children = Vec::new();
    if !node.children.is_empty() {
        if depth >= MENU_MAX_DEPTH || *nodes_seen >= MENU_MAX_NODES {
            *hit_limit = true;
        } else {
            let cap = node.children.len().min(MAX_MENU_CHILDREN_PER_NODE);
            if node.children.len() > MAX_MENU_CHILDREN_PER_NODE {
                *hit_limit = true;
            }
            children.reserve(cap.min(32));
            for child in node.children.into_iter().take(MAX_MENU_CHILDREN_PER_NODE) {
                if *nodes_seen >= MENU_MAX_NODES {
                    *hit_limit = true;
                    break;
                }
                children.push(clamp_ui_node(child, depth + 1, nodes_seen, hit_limit));
            }
        }
    }

    UiNode {
        role,
        title,
        enabled: node.enabled,
        separator: node.separator,
        cmd_char,
        cmd_modifiers: node.cmd_modifiers,
        cmd_glyph: node.cmd_glyph,
        cmd_virtual_key: node.cmd_virtual_key,
        children,
    }
}

/// Checks whether a display environment variable value is non-empty, non-whitespace, and NUL-free.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn is_usable_display_env(raw: Option<&std::ffi::OsStr>) -> bool {
    let Some(val) = raw else {
        return false;
    };
    let lossy = val.to_string_lossy();
    !lossy.contains('\0') && !lossy.trim().is_empty()
}
