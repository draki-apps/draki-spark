#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use crate::runtime_bridge as rb;

#[test]
fn config_reload_preserves_pin_toast_across_full_lifecycle() {
    let _guard = rb::launcher_test_guard();
    let _marks = rb::ClearMarksGuard::new();
    let dir = TestTemp::new("spark-mark-toast-reload");
    let work = dir.path().join("work_sub");
    std::fs::create_dir_all(&work).unwrap();
    let work_path = work.display().to_string();
    let mut folder = footer_item("work", "folder", "open_path", &work_path, true, true, "");
    folder.title = "work_sub".to_string();

    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![folder.clone()]));
    state.vim_normal = true;

    // Hidden launcher returns stale without clearing toast.
    {
        let _hidden = rb::LauncherVisibilityGuard::set(false);
        state.status_toast = "Keep while hidden".to_string();
        assert!(poll_search(state.do_reload_host_config()).stale);
        assert_eq!(state.status_toast, "Keep while hidden");
    }

    let _visible = rb::LauncherVisibilityGuard::set(true);
    state.status_toast.clear();

    // Pinning sets toast; visible reload (even after a stale intermediate snapshot) preserves it.
    drop(state.mark_key("m".into()));
    drop(state.mark_key("w".into()));
    assert_eq!(state.status_toast, "Pinned work_sub to 'w");

    let reload = poll_search(state.do_reload_host_config());
    assert!(!reload.stale, "visible launcher reload must run search");
    assert_ne!(reload.status_hint, "Pinned work_sub to 'w");
    state.apply_search_snapshot(rb::SearchSnapshot::stale());
    assert_eq!(state.status_toast, "Pinned work_sub to 'w");
    state.apply_search_snapshot(reload);
    assert_eq!(state.status_toast, "Pinned work_sub to 'w");

    // Preserve flag is one-shot: a later snapshot updates status_toast normally.
    let mut post_reload = footer_snapshot(vec![folder.clone()]);
    post_reload.status_hint = "Post-reload hint".to_string();
    state.apply_search_snapshot(post_reload);
    assert_eq!(state.status_toast, "Post-reload hint");

    // A new query superseding an unapplied reload clears `preserve_toast_on_reload`, drops the
    // superseded reload snapshot out of order, and updates `status_toast` from the new search.
    let mut unapplied_reload = poll_search(state.do_reload_host_config());
    assert!(state.internal.preserve_toast_on_reload);
    assert!(!unapplied_reload.stale && unapplied_reload.generation > 0);
    unapplied_reload.status_hint = "Stale reload hint".to_string();

    state.vim_normal = false;
    let mut superseded = poll_search(state.set_query("work".into()));
    assert!(!state.internal.preserve_toast_on_reload);
    assert!(!state.status_toast.is_empty());
    assert_ne!(state.status_toast, "Post-reload hint");
    assert!(superseded.generation > unapplied_reload.generation);
    let tier1_work_toast = state.status_toast.clone();

    state.apply_search_snapshot(unapplied_reload);
    assert_eq!(state.status_toast, tier1_work_toast);

    superseded.status_hint = "Superseded query hint".to_string();
    state.apply_search_snapshot(superseded);
    assert_eq!(state.status_toast, "Superseded query hint");

    // A Tier-2-only query (`instant == None`) superseding a reload clears `status_toast` immediately.
    drop(state.do_reload_host_config());
    assert!(state.internal.preserve_toast_on_reload);
    let cb_future = state.set_query("cb ".into());
    assert!(!state.internal.preserve_toast_on_reload);
    assert!(state.status_toast.is_empty());
    assert!(state.searching);
    let mut cb_snap = poll_search(cb_future);
    cb_snap.status_hint = "Clipboard query hint".to_string();
    state.apply_search_snapshot(cb_snap);
    assert_eq!(state.status_toast, "Clipboard query hint");

    // Reloading with an empty status_toast must NOT suppress the reload snapshot's status_hint.
    state.status_toast.clear();
    let mut empty_toast_reload = poll_search(state.do_reload_host_config());
    assert!(!empty_toast_reload.stale);
    empty_toast_reload.status_hint = "Reload hint".to_string();
    state.apply_search_snapshot(empty_toast_reload);
    assert_eq!(state.status_toast, "Reload hint");

    // Reloading while in active mark_mode returns stale and keeps mark_mode intact.
    state.apply_search_snapshot(footer_snapshot(vec![folder]));
    state.vim_normal = true;
    drop(state.mark_key("m".into()));
    assert_eq!(state.mark_mode, "set");
    assert!(poll_search(state.do_reload_host_config()).stale);
    assert_eq!(state.mark_mode, "set");
}

#[test]
fn superseded_resolved_snapshot_does_not_leak_live_grep_flags_into_input() {
    let _guard = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _clear_ctx = ClearDirContextGuard;
    let dir = TestTemp::new("spark-rg-stale-order");
    let dir_str = dir.path().display().to_string();
    let expected_dir = super::switch_plan::display_dir(&dir_str);
    rb::set_directory_context(&dir_str);

    let mut state = State::default();
    let mut bare_rg_snap = poll_search(state.set_query("rg ".into()));
    let expected_bare_engine = format!("rg {expected_dir} --ignore-case");
    assert!(
        !bare_rg_snap.stale && bare_rg_snap.generation > 0,
        "bare rg search must complete with a real generation"
    );
    assert_eq!(state.internal.ring_dir, expected_dir);
    assert_eq!(state.context_path_pill, expected_dir);
    assert_eq!(state.internal.engine_query, expected_bare_engine);
    assert_eq!(bare_rg_snap.query, expected_bare_engine);
    bare_rg_snap.status_hint = "stale bare rg hint".to_string();
    bare_rg_snap.items = vec![footer_item(
        "stale-bare-row",
        "file",
        "open_path",
        &dir_str,
        true,
        true,
        "",
    )];

    // User types pattern into collapsed pill BEFORE bare_rg_snap's GPUI callback runs.
    let mut needle_snap = poll_search(state.do_set_query_input("AlphaNeedle".into()));
    let expected_needle_engine = format!("rg {expected_dir} --ignore-case AlphaNeedle");
    assert!(
        !needle_snap.stale && needle_snap.generation > bare_rg_snap.generation,
        "later query must advance the search generation"
    );
    assert_eq!(state.query, "rg AlphaNeedle");
    assert_eq!(state.query_input, "AlphaNeedle");
    assert_eq!(state.internal.engine_query, expected_needle_engine);
    assert_eq!(needle_snap.query, expected_needle_engine);
    needle_snap.status_hint = "latest needle hint".to_string();

    // Out-of-order delivery through `do_apply_search_results` must drop `bare_rg_snap` as
    // superseded AND short-circuit before `maybe_load_selected_preview(false)`.
    let sample_file = dir.path().join("sample.rs");
    std::fs::write(&sample_file, b"fn AlphaNeedle() {}\n").unwrap();
    state.selected_path = sample_file.display().to_string();
    state.selected_can_preview = true;
    state.preview_open = false;

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let superseded_preview = rt.block_on(state.do_apply_search_results(bare_rg_snap));
    assert!(superseded_preview.stale);
    assert!(!state.preview_open && !state.preview_loading);
    assert_eq!(state.query, "rg AlphaNeedle");
    assert_eq!(state.query_input, "AlphaNeedle");
    assert_eq!(state.context_path_pill, expected_dir);
    assert_eq!(state.internal.clean_query, "rg AlphaNeedle");
    assert_eq!(state.internal.engine_query, expected_needle_engine);
    assert!(state.items.is_empty());
    assert!(state.status_toast.is_empty());
    assert!(state.searching);

    // Applying the latest snapshot resolves cleanly without leaking engine flags or path.
    state.apply_search_snapshot(needle_snap);
    assert_eq!(state.trigger_kind, "live-grep");
    assert_eq!(state.query, "rg AlphaNeedle");
    assert_eq!(state.query_input, "AlphaNeedle");
    assert_eq!(state.context_path_pill, expected_dir);
    assert_eq!(state.status_toast, "latest needle hint");
    assert!(!state.searching);
}

#[test]
fn generation_supersede_covers_flag_toggle_buffer_marks_and_synthetic() {
    let _guard = rb::launcher_test_guard();
    let _runtime = rb::install();
    let _clear_ctx = ClearDirContextGuard;
    let dir = TestTemp::new("spark-gen-boundaries");
    let dir_str = dir.path().display().to_string();
    let expected_dir = super::switch_plan::display_dir(&dir_str);
    rb::set_directory_context(&dir_str);

    // Flag toggle superseding a prior resolved Live Grep snapshot keeps clean user input.
    let mut state = State::default();
    let mut old_flag_snap = poll_search(state.set_query("rg AlphaNeedle".into()));
    assert!(!old_flag_snap.stale && old_flag_snap.generation > 0);
    old_flag_snap.status_hint = "old ignore-case hint".to_string();

    let mut case_snap = poll_search(state.do_toggle_query_flag(0));
    let expected_case_engine = format!("rg {expected_dir} --case-sensitive AlphaNeedle");
    assert!(!case_snap.stale && case_snap.generation > old_flag_snap.generation);
    assert_eq!(state.internal.engine_query, expected_case_engine);
    assert_eq!(case_snap.query, expected_case_engine);
    case_snap.status_hint = "case-sensitive hint".to_string();

    state.apply_search_snapshot(old_flag_snap);
    assert_eq!(state.query_input, "AlphaNeedle");
    assert!(state.status_toast.is_empty());
    assert!(state.searching);

    state.apply_search_snapshot(case_snap);
    assert_eq!(state.query_input, "AlphaNeedle");
    assert_eq!(state.status_toast, "case-sensitive hint");
    assert!(!state.searching);

    // `buf ` and `mk ` stamp real generations and are dropped when superseded.
    let mut buf_snap = poll_search(state.set_query("buf ".into()));
    assert!(!buf_snap.stale && buf_snap.generation > 0);
    buf_snap.status_hint = "stale buf hint".to_string();

    let mut mk_snap = poll_search(state.set_query("mk ".into()));
    assert!(!mk_snap.stale && mk_snap.generation > buf_snap.generation);
    mk_snap.status_hint = "stale mk hint".to_string();

    // Superseding `buf ` / `mk ` with an in-flight Tier-2 query keeps `searching == true` when
    // superseded `buf_snap` arrives, then clears `searching` only when `cb_snap` resolves.
    let cb_future = state.set_query("cb ".into());
    assert!(state.searching);
    assert!(state.status_toast.is_empty());
    state.apply_search_snapshot(buf_snap);
    assert!(state.searching);
    assert_eq!(state.trigger_kind, "clipboard");
    assert!(state.status_toast.is_empty());

    let mut cb_snap = poll_search(cb_future);
    cb_snap.status_hint = "latest cb hint".to_string();
    state.apply_search_snapshot(cb_snap);
    assert!(!state.searching);
    assert_eq!(state.status_toast, "latest cb hint");

    // Clearing to empty query paints Tier-1 synchronously (`!searching`) and supersedes `mk_snap`
    // without leaking stale hints or trigger chrome.
    drop(state.set_query(String::new()));
    assert!(state.query.is_empty() && !state.searching);
    assert_eq!(state.trigger_kind, "none");
    let tier1_empty_toast = state.status_toast.clone();
    assert!(!tier1_empty_toast.is_empty());

    state.apply_search_snapshot(mk_snap);
    assert!(!state.searching);
    assert_eq!(state.trigger_kind, "none");
    assert_eq!(state.status_toast, tier1_empty_toast);

    // Synthetic snapshot (`generation == 0`) still applies even after real generations ran.
    let mut synthetic = footer_snapshot(vec![]);
    synthetic.status_hint = "synthetic applied".to_string();
    state.apply_search_snapshot(synthetic);
    assert_eq!(state.status_toast, "synthetic applied");
}
