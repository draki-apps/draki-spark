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

    // A new query superseding an unapplied reload clears `preserve_toast_on_reload`.
    drop(state.do_reload_host_config());
    state.vim_normal = false;
    let mut superseded = poll_search(state.set_query("work".into()));
    assert!(state.status_toast.is_empty());
    superseded.status_hint = "Superseded query hint".to_string();
    state.apply_search_snapshot(superseded);
    assert_eq!(state.status_toast, "Superseded query hint");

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
