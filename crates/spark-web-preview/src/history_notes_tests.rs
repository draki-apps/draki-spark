use crate::engine::{HistoryMatchTier, QueryHistoryStore};
use crate::generated::page_home;

#[test]
fn zsh_ghost_autosuggest_ctrl_e_and_word_accept_preserve_prefix_case() {
    let mut state = page_home::State::default();
    assert!(!state.has_ghost);
    assert!(state.ghost_suffix.is_empty());

    // Typing mixed-case prefix `GPT ` suggests `summarize` while keeping `GPT ` casing
    state.set_query("GPT ".to_string());
    assert!(state.has_ghost);
    assert_eq!(state.ghost_suffix, "summarize");
    assert_eq!(state.ghost_full_query, "GPT summarize");

    // Word-by-word accept (`Alt+ArrowRight`) on multi-segment path/query
    state.set_query("note ".to_string());
    assert!(state.has_ghost);
    assert_eq!(state.ghost_suffix, "#work");

    state.set_query("~/projects/".to_string());
    assert!(state.has_ghost);
    assert_eq!(state.ghost_suffix, "spark/Cargo.toml");
    state.accept_ghost_word();
    assert_eq!(state.query, "~/projects/spark");
    assert!(state.has_ghost);
    assert_eq!(state.ghost_suffix, "/Cargo.toml");

    // Full accept (`Ctrl+E` / clickable `⌃E` badge)
    state.accept_ghost();
    assert_eq!(state.query, "~/projects/spark/Cargo.toml");
    assert!(!state.has_ghost);
}

#[test]
fn alt_arrow_up_and_down_cycle_history_and_restore_saved_draft() {
    let mut state = page_home::State::default();

    // Start typing a draft prefix `gpt ` -> cycle matching `gpt ...` entries -> restore `gpt `
    state.set_query("gpt ".to_string());
    assert!(!state.history_cycling);

    state.history_prev();
    assert!(state.history_cycling);
    assert_eq!(state.query, "gpt summarize");
    assert_eq!(state.history_pos_label, "1/2");

    state.history_prev();
    assert_eq!(state.query, "gpt @ollama fix");
    assert_eq!(state.history_pos_label, "2/2");

    // Stepping newer returns to `gpt summarize`, then restores exact `"gpt "` draft
    state.history_next();
    assert_eq!(state.query, "gpt summarize");
    assert!(state.history_cycling);

    state.history_next();
    assert_eq!(state.query, "gpt ");
    assert!(!state.history_cycling);
    assert!(state.history_pos_label.is_empty());

    // Empty-query draft cycling restores empty draft
    state.clear_query();
    state.history_prev();
    assert_eq!(state.query, "note #work");
    state.history_next();
    assert_eq!(state.query, "");
}

#[test]
fn ctrl_r_fuzzy_history_highlights_match_spans_and_esc_restores_draft() {
    let store = QueryHistoryStore::seeded();
    let hits = store.search("ollama", 10);
    assert!(!hits.is_empty());
    assert_eq!(hits[0].entry.query, "gpt @ollama fix");
    assert_eq!(hits[0].tier, HistoryMatchTier::WordBoundary);
    assert_eq!(hits[0].spans.s0, "gpt @");
    assert_eq!(hits[0].spans.m0, "ollama");
    assert_eq!(hits[0].spans.s1, " fix");

    // Ordered subsequence highlights non-contiguous spans on valid UTF-8 boundaries
    let sub_hits = store.search("nwk", 10);
    assert!(sub_hits.iter().any(|h| {
        let reassembled = format!(
            "{}{}{}{}{}{}{}{}{}",
            h.spans.s0,
            h.spans.m0,
            h.spans.s1,
            h.spans.m1,
            h.spans.s2,
            h.spans.m2,
            h.spans.s3,
            h.spans.m3,
            h.spans.s4
        );
        reassembled == h.entry.query && !h.spans.m0.is_empty()
    }));

    // End-to-end State Ctrl+R flow: Esc restores original draft; Enter loads selected hit
    let mut state = page_home::State::default();
    state.set_query("draft before ctrl-r".to_string());
    state.open_history_search();
    assert!(state.show_history_search);
    assert_eq!(state.history_restore_query, "draft before ctrl-r");

    state.set_history_search_query("cargo".to_string());
    assert!(!state.history_hits.is_empty());
    assert_eq!(state.history_hits[0].m0.to_lowercase(), "cargo");

    // Esc cancels and restores `"draft before ctrl-r"`
    state.close_history_restore();
    assert!(!state.show_history_search);
    assert_eq!(state.query, "draft before ctrl-r");

    // Re-open Ctrl+R, filter `128`, confirm with Enter
    state.open_history_search();
    state.set_history_search_query("128".to_string());
    state.history_confirm();
    assert!(!state.show_history_search);
    assert_eq!(state.query, "= 128 * 4");
    assert_eq!(state.items[0].title, "512");
}

#[test]
fn quick_notes_scratchpad_drawer_pins_tags_checkboxes_and_webdav_sync() {
    let mut state = page_home::State::default();
    assert_eq!(state.webdav_status, "synced");
    assert_eq!(state.pinned_notes.len(), 2);
    assert_eq!(state.recent_notes.len(), 2);

    // Typing `note` populates inline interactive preview blocks & task counts
    state.set_query("note".to_string());
    assert_eq!(state.preview_note_id, "note-1");
    assert!(state.preview_note_pinned);
    assert_eq!(state.preview_note_tasks_label, "4/5 tasks");
    assert!(state.preview_note_blocks.iter().any(|b| b.is_task));

    // Toggle unchecked task in `note-1` -> flips `- [ ]` to `- [x]` (5/5 tasks) & marks WebDAV pending
    let unchecked_payload = state
        .preview_note_blocks
        .iter()
        .find(|b| b.is_task && !b.checked)
        .map(|b| b.toggle_payload.clone())
        .expect("expected one unchecked task in note-1");
    state.toggle_note_task(unchecked_payload);
    assert_eq!(state.preview_note_tasks_label, "5/5 tasks");
    assert_eq!(state.webdav_status, "pending");

    // Open Quick Notes Scratchpad drawer, filter by `#ai`, append task, pin note, and sync WebDAV
    state.open_notes_for_active();
    assert!(state.show_notes_drawer);

    state.toggle_notes_tag("#ai".to_string());
    assert_eq!(state.notes_active_tag, "#ai");
    assert_eq!(state.active_note_id, "note-3");
    assert_eq!(state.active_note_tasks_label, "2/3 tasks");

    state.set_notes_quick_input("Verify local Ollama tool-call latency".to_string());
    state.submit_notes_quick_task();
    assert!(state.notes_quick_input.is_empty());
    assert_eq!(state.active_note_tasks_label, "2/4 tasks");

    state.toggle_pin_note("note-3".to_string());
    assert!(state.active_note_pinned);

    state.sync_webdav_now();
    assert_eq!(state.webdav_status, "synced");
    assert!(state.webdav_label.contains("ETag v43"));
}

#[test]
fn synthetic_history_and_notes_contain_zero_personal_or_host_paths() {
    let mac_prefix = concat!("/", "Users", "/");
    let linux_prefix = concat!("/", "home", "/");
    let state = page_home::State::default();
    for hit in &state.history_hits {
        assert!(!hit.query.contains(mac_prefix));
        assert!(!hit.query.contains(linux_prefix));
    }
    for card in state.pinned_notes.iter().chain(state.recent_notes.iter()) {
        assert!(!card.title.contains(mac_prefix));
        assert!(!card.snippet.contains(mac_prefix));
        assert!(!card.title.contains(linux_prefix));
        assert!(!card.snippet.contains(linux_prefix));
    }
}
