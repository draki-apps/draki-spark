use super::super::tests_support::{ClearDirContextGuard, TestTemp};
use super::*;

fn ring_tool(
    id: &str,
    label: &str,
    keyword: &str,
    tab_order: i32,
) -> crate::runtime_bridge::RingTool {
    crate::runtime_bridge::RingTool {
        id: id.into(),
        label: label.into(),
        keyword: keyword.into(),
        tab_order,
    }
}

#[test]
fn os_aware_shortcut_hints_format_per_platform() {
    assert_eq!(format_shortcut_hint("Q", true), "⌥Q");
    assert_eq!(format_shortcut_hint("R", true), "⌥R");
    assert_eq!(format_shortcut_hint("Q", false), "Alt+Q");
    assert_eq!(format_shortcut_hint("R", false), "Alt+R");
    assert_eq!(
        toggle_tooltip("Case sensitive", "Q", true),
        "Case sensitive (⌥Q)"
    );
    assert_eq!(
        toggle_tooltip("Case sensitive", "Q", false),
        "Case sensitive (Alt+Q)"
    );
}

#[test]
fn single_tool_ring_produces_no_switchable_siblings() {
    let mut state = State::default();
    state.internal.ring_dir.clear();
    assert!(state.ring_tools().is_none());
    state.sync_mode_pills();
    assert!(state.mode_pills.is_empty());

    let single = [ring_tool("files", "Files", "", 10)];
    state.internal.trigger_keyword = "unknown".into();
    assert!(!state.trigger_matches_ring(&single));
    assert_eq!(state.active_ring_id(&single), "files");
}

#[test]
fn third_party_directory_plugin_matches_ring_and_activates() {
    let tools = vec![
        ring_tool("files", "Files", "", 10),
        ring_tool("todo", "TODO Scan", "todo", 20),
    ];
    let mut state = State::default();
    state.internal.trigger_keyword = "todo".into();
    state.query_input = "fixme".into();
    assert!(state.trigger_matches_ring(&tools));
    assert_eq!(state.active_ring_id(&tools), "todo");
    assert_eq!(state.query_for_ring_tool(&tools[1]), "todo fixme");

    state.internal.trigger_keyword = "unknown".into();
    assert!(!state.trigger_matches_ring(&tools));
    assert_eq!(state.active_ring_id(&tools), "files");
}

#[test]
fn directory_ring_cycles_forward_backward_and_selects_directly() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _clear_ctx = ClearDirContextGuard;
    crate::runtime_bridge::install();
    let dir = TestTemp::new("spark-switch-ring-cycle");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        b"[package]\nname = \"ring-demo\"\n",
    )
    .unwrap();
    let mut state = State::default();
    let browse = format!("{}/ needle", dir.path().display());
    drop(state.set_query(browse));
    assert_eq!(state.mode_pills.len(), 3);
    assert_eq!(state.mode_pills[0].id, "files");
    assert!(state.mode_pills[0].active);

    drop(state.cycle_mode(1));
    assert_eq!(state.internal.trigger_keyword, "rg");
    assert!(state.mode_pills[1].active);

    drop(state.cycle_mode(-1));
    assert_eq!(state.trigger_kind, "files");
    assert!(state.mode_pills[0].active);

    drop(state.select_mode("crate".into()));
    assert_eq!(state.internal.trigger_keyword, "crate");
    assert!(state.mode_pills[2].active);
}
