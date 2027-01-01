use std::ffi::c_void;
use std::time::Instant;

use super::ffi::{
    AX_API_DISABLED, AxNames, activate_pid, array_at, array_len, copy_array, copy_bool,
    copy_element, copy_i64, copy_string, create_app, ensure_access, map_ax_error, perform, retain,
    set_timeout,
};
use super::{
    AxCallError, MENU_MAX_DEPTH, MENU_MAX_NODES, MENU_WALK_TIMEOUT, MenuCollect, UiNode,
    walk_expired,
};

struct WalkState {
    nodes: usize,
    started: Instant,
    timed_out: bool,
    hit_node_limit: bool,
}

pub(super) fn collect_menu(pid: i32) -> Result<MenuCollect, AxCallError> {
    ensure_access()?;
    if pid <= 0 {
        return Err(AxCallError::Failed("invalid application".to_owned()));
    }
    let Some(app) = create_app(pid) else {
        return Err(AxCallError::Failed(
            "couldn't reach that application".to_owned(),
        ));
    };
    let Some(names) = AxNames::new() else {
        return Err(AxCallError::Failed(
            "couldn't prepare Accessibility attributes".to_owned(),
        ));
    };
    set_timeout(app.as_ptr(), 0.05);
    let Some(menu_bar) = copy_element(app.as_ptr(), &names.menu_bar) else {
        return Ok(MenuCollect {
            root: UiNode::new("AXMenuBar", ""),
            timed_out: false,
            hit_node_limit: false,
        });
    };
    let mut state = WalkState {
        nodes: 0,
        started: Instant::now(),
        timed_out: false,
        hit_node_limit: false,
    };
    let root = read_node(menu_bar.as_ptr(), &names, 0, &mut state);
    Ok(MenuCollect {
        root,
        timed_out: state.timed_out,
        hit_node_limit: state.hit_node_limit,
    })
}

pub(super) fn press_menu_path(pid: i32, path: &[usize]) -> Result<String, AxCallError> {
    ensure_access()?;
    if pid <= 0 || path.is_empty() {
        return Err(AxCallError::Failed("invalid menu path".to_owned()));
    }
    let _ = activate_pid(pid);
    let Some(app) = create_app(pid) else {
        return Err(AxCallError::Failed(
            "couldn't reach that application".to_owned(),
        ));
    };
    let Some(names) = AxNames::new() else {
        return Err(AxCallError::Failed(
            "couldn't prepare Accessibility attributes".to_owned(),
        ));
    };
    set_timeout(app.as_ptr(), 0.08);
    let Some(menu_bar) = copy_element(app.as_ptr(), &names.menu_bar) else {
        return Err(AxCallError::Failed("that app has no menu bar".to_owned()));
    };
    let mut held = vec![menu_bar];
    for index in path {
        let parent = held.last().expect("menu walk keeps a parent").as_ptr();
        set_timeout(parent, 0.05);
        let Some(children) = copy_array(parent, &names.children) else {
            return Err(AxCallError::Failed(
                "that menu item is no longer available".to_owned(),
            ));
        };
        if *index >= array_len(children.as_ptr()) {
            return Err(AxCallError::Failed(
                "that menu item is no longer available".to_owned(),
            ));
        }
        let child = array_at(children.as_ptr(), *index);
        let Some(retained) = retain(child) else {
            return Err(AxCallError::Failed(
                "that menu item is no longer available".to_owned(),
            ));
        };
        held.push(retained);
    }
    let target = held.last().expect("menu path is non-empty").as_ptr();
    set_timeout(target, 0.08);
    let title = copy_string(target, &names.title);
    let pressed = perform(target, &names.press);
    if pressed == AX_API_DISABLED {
        return Err(AxCallError::Untrusted);
    }
    if pressed != 0 {
        return Err(map_ax_error(pressed, "couldn't run that menu command"));
    }
    if title.trim().is_empty() {
        Ok("menu command".to_owned())
    } else {
        Ok(title.trim().to_owned())
    }
}

fn read_node(element: *mut c_void, names: &AxNames, depth: usize, state: &mut WalkState) -> UiNode {
    if element.is_null() {
        return UiNode::new("", "");
    }
    if state.nodes >= MENU_MAX_NODES {
        state.hit_node_limit = true;
        return UiNode::new("", "");
    }
    if walk_expired(state.started, MENU_WALK_TIMEOUT, Instant::now()) {
        state.timed_out = true;
        return UiNode::new("", "");
    }
    state.nodes += 1;
    set_timeout(element, 0.05);
    let role = copy_string(element, &names.role);
    let title = copy_string(element, &names.title);
    let subrole = copy_string(element, &names.subrole);
    let enabled = copy_bool(element, &names.enabled).unwrap_or(true);
    let separator = is_separator(&role, &subrole, &title);
    let (cmd_char, cmd_modifiers, cmd_glyph, cmd_virtual_key) = if role == "AXMenuItem" {
        (
            copy_string(element, &names.cmd_char),
            copy_i64(element, &names.cmd_mods).unwrap_or(0),
            copy_i64(element, &names.cmd_glyph).unwrap_or(0),
            copy_i64(element, &names.cmd_virtual).unwrap_or(-1),
        )
    } else {
        (String::new(), 0, 0, -1)
    };
    let mut children = Vec::new();
    let can_descend = !separator
        && enabled
        && depth < MENU_MAX_DEPTH
        && !state.timed_out
        && !state.hit_node_limit;
    if can_descend && let Some(array) = copy_array(element, &names.children) {
        let count = array_len(array.as_ptr()).min(400);
        for index in 0..count {
            if state.nodes >= MENU_MAX_NODES {
                state.hit_node_limit = true;
                break;
            }
            if walk_expired(state.started, MENU_WALK_TIMEOUT, Instant::now()) {
                state.timed_out = true;
                break;
            }
            children.push(read_node(
                array_at(array.as_ptr(), index),
                names,
                depth + 1,
                state,
            ));
        }
    }
    UiNode {
        role,
        title,
        enabled,
        separator,
        cmd_char,
        cmd_modifiers,
        cmd_glyph,
        cmd_virtual_key,
        children,
    }
}

fn is_separator(role: &str, subrole: &str, title: &str) -> bool {
    let role_lower = role.to_ascii_lowercase();
    let sub_lower = subrole.to_ascii_lowercase();
    role_lower.contains("separator")
        || sub_lower.contains("separator")
        || (role == "AXMenuItem" && title.trim().is_empty())
}
