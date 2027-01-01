#![cfg(test)]
use super::super::*;
use super::switch_plan::*;
use super::tests_support::*;
use super::*;

struct ClearDirContextGuard;

impl Drop for ClearDirContextGuard {
    fn drop(&mut self) {
        crate::runtime_bridge::clear_directory_context();
    }
}

fn grep_flags(case: bool, word: bool, regex: bool, ignored: bool) -> GrepFlags {
    GrepFlags {
        case_sensitive: case,
        word,
        regex,
        ignored,
    }
}

#[test]
fn single_line_collapses_row_breaks_and_trims() {
    assert_eq!(single_line("  hello\nworld\t"), "hello world");
    assert_eq!(single_line("a\r\nb"), "a b");
    assert_eq!(single_line("\t\n"), "");
}

#[test]
fn view_cycle_preserves_the_filter_and_omits_the_default_token() {
    let top = vec![
        ("cpu".into(), "CPU".into()),
        ("memory".into(), "Memory".into()),
    ];
    assert_eq!(
        cycle_view_query("top", "mem foo", &top, "cpu", 1),
        "top foo"
    );
    assert_eq!(
        cycle_view_query("top", "foo", &top, "cpu", -1),
        "top mem foo"
    );
    let docker = vec![
        ("containers".into(), "Containers".into()),
        ("images".into(), "Images".into()),
    ];
    assert_eq!(
        cycle_view_query("dk", "images nginx", &docker, "containers", 1),
        "dk nginx"
    );
    assert_eq!(
        cycle_view_query("dk", "nginx", &docker, "containers", 1),
        "dk images nginx"
    );
    let k8s = vec![
        ("pods".into(), "Pods".into()),
        ("contexts".into(), "Contexts".into()),
        ("namespaces".into(), "Namespaces".into()),
        ("port-forward".into(), "Port Forward".into()),
    ];
    assert_eq!(
        cycle_view_query("k8s", "ctx foo", &k8s, "pods", 1),
        "k8s ns foo"
    );
    assert_eq!(
        cycle_view_query("k8s", "ns foo", &k8s, "pods", 1),
        "k8s pf foo"
    );
    assert_eq!(
        cycle_view_query("k8s", "pf foo", &k8s, "pods", 1),
        "k8s foo"
    );
    assert_eq!(
        cycle_view_query("k8s", "foo", &k8s, "pods", 1),
        "k8s ctx foo"
    );
}

#[test]
fn grep_engine_query_keeps_flags_and_the_path_out_of_the_visible_text() {
    let flags = grep_flags(false, false, true, false);
    assert_eq!(
        compose_grep_query("rg", "", "needle", flags),
        "rg --ignore-case needle"
    );
    let flagged = grep_flags(true, true, false, true);
    assert_eq!(
        compose_grep_query("rg", "~/proj", "needle", flagged),
        "rg ~/proj --case-sensitive --word-regexp --fixed-strings --no-ignore --hidden needle"
    );
    assert_eq!(
        split_leading_path("~/proj needle"),
        Some(("~/proj".into(), "needle".into()))
    );
    assert_eq!(
        split_files_query("~/proj/ foo"),
        ("~/proj".into(), "foo".into())
    );
    assert_eq!(files_query("~/proj", "foo"), "~/proj/foo");
}

#[test]
fn preview_leap_keys_leave_query_toggles_and_secondary_leaps_free() {
    let mut state = State::default();
    let mut snap = footer_snapshot(Vec::new());
    snap.query = "rg needle".to_string();
    snap.trigger_kind = "live-grep".to_string();
    snap.trigger_keyword = "rg".to_string();
    state.apply_search_snapshot(snap);

    assert!(!state.query_toggles.is_empty());
    let mut unique = std::collections::BTreeSet::new();
    for key in PREVIEW_LEAP_KEYS {
        assert!(unique.insert(key), "duplicate preview leap key `{key}`");
        assert!(
            !LEAP_LETTERS.contains(&key),
            "preview leap key `{key}` collides with secondary leap letters"
        );
    }
    for toggle in &state.query_toggles {
        assert!(
            !PREVIEW_LEAP_KEYS.contains(&toggle.leap_key.as_str()),
            "preview leap keys collide with query toggle `{}` (`{}`)",
            toggle.id,
            toggle.leap_key
        );
    }
}

#[test]
fn tab_cycles_files_and_live_grep_without_losing_the_filter() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _clear_ctx = ClearDirContextGuard;
    crate::runtime_bridge::install();
    let dir = TestTemp::new("spark-ring-dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        b"[package]\nname = \"demo\"\n",
    )
    .unwrap();
    let expected_dir = display_dir(&dir.path().display().to_string());
    let mut state = State::default();
    let browse = format!("{}/ foo", dir.path().display());
    drop(state.set_query(browse));
    assert_eq!(state.trigger_kind, "files");
    let pills: Vec<_> = state
        .mode_pills
        .iter()
        .map(|pill| (pill.id.as_str(), pill.active))
        .collect();
    assert_eq!(
        pills,
        vec![("files", true), ("rg", false), ("crate", false)]
    );

    drop(state.cycle_mode(1));
    assert_eq!(state.internal.trigger_keyword, "rg");
    assert_eq!(state.query, "rg foo");
    assert_eq!(state.query_input, "foo");
    assert_eq!(state.context_path_pill, expected_dir);
    assert_eq!(
        state.internal.engine_query,
        format!("rg {expected_dir} --ignore-case foo")
    );

    drop(state.cycle_mode(1));
    assert_eq!(state.internal.trigger_keyword, "crate");
    assert_eq!(state.query, "crate foo");
    assert_eq!(state.query_input, "foo");
    assert!(state.context_path_pill.is_empty());

    drop(state.cycle_mode(1));
    assert_eq!(state.trigger_kind, "files");
    assert_eq!(state.query, format!("{expected_dir}/foo"));
}

#[test]
fn manifest_views_cycle_from_the_loaded_plugins() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::install();
    let mut state = State::default();
    drop(state.set_query("top mem foo".to_string()));
    assert_eq!(state.internal.trigger_keyword, "top");
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "top foo");
    assert!(
        state
            .mode_pills
            .iter()
            .any(|pill| pill.id == "cpu" && pill.active)
    );
    drop(state.cycle_mode(-1));
    assert_eq!(state.query, "top mem foo");

    drop(state.set_query("dk images nginx".to_string()));
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "dk nginx");
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "dk images nginx");

    drop(state.set_query("k8s ctx foo".to_string()));
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "k8s ns foo");
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "k8s pf foo");
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "k8s foo");
    drop(state.cycle_mode(1));
    assert_eq!(state.query, "k8s ctx foo");
}

#[test]
fn ripgrep_toggles_and_a_typed_path_pill_do_not_pollute_the_field() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _clear_ctx = ClearDirContextGuard;
    crate::runtime_bridge::install();
    let mut state = State::default();
    drop(state.set_query("rg ~/nowhere needle".to_string()));
    assert_eq!(state.query, "rg needle");
    assert_eq!(state.query_input, "needle");
    assert_eq!(state.context_path_pill, "~/nowhere");
    assert_eq!(
        state.internal.engine_query,
        "rg ~/nowhere --ignore-case needle"
    );
    let enabled = |s: &State| -> Vec<bool> { s.query_toggles.iter().map(|t| t.enabled).collect() };
    assert_eq!(enabled(&state), vec![false, false, true, false]);

    drop(state.toggle_query_flag(0));
    assert_eq!(enabled(&state), vec![true, false, true, false]);
    assert_eq!(
        state.internal.engine_query,
        "rg ~/nowhere --case-sensitive needle"
    );
    drop(state.toggle_query_flag(1));
    drop(state.toggle_query_flag(2));
    drop(state.toggle_query_flag(3));
    assert_eq!(enabled(&state), vec![true, true, false, true]);
    assert_eq!(state.query, "rg needle");
    assert_eq!(state.query_input, "needle");
    assert_eq!(
        state.internal.engine_query,
        "rg ~/nowhere --case-sensitive --word-regexp --fixed-strings --no-ignore --hidden needle"
    );

    drop(state.toggle_query_flag(0));
    assert_eq!(enabled(&state), vec![false, true, false, true]);
    assert_eq!(
        state.internal.engine_query,
        "rg ~/nowhere --ignore-case --word-regexp --fixed-strings --no-ignore --hidden needle"
    );

    drop(state.clear_context_path());
    assert!(state.context_path_pill.is_empty());
    assert_eq!(
        state.internal.engine_query,
        "rg --ignore-case --word-regexp --fixed-strings --no-ignore --hidden needle"
    );
}
