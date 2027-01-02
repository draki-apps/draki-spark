#![cfg(test)]
use super::preview_rich::{build_rich_item_preview, can_rich_preview_item, compute_text_stats};
use super::super::super::{DisplayItem, State};
use super::super::tests_support::*;

fn rich_snapshot_item(
    id: &str,
    kind: &str,
    title: &str,
    subtitle: &str,
    preview_text: &str,
    badge: &str,
) -> crate::runtime_bridge::SnapshotItem {
    let mut item = footer_item(id, kind, "copy_text", "", false, false, "");
    item.title = title.to_string();
    item.subtitle = subtitle.to_string();
    item.preview_text = preview_text.to_string();
    item.badge = badge.to_string();
    item
}

fn sample_web_addr(host: &str, tail: &str) -> String {
    let mut out = String::from("https");
    out.push_str("://");
    out.push_str(host);
    out.push_str(tail);
    out
}

#[test]
fn rich_split_preview_renders_full_multiline_content_and_stats_across_non_file_kinds() {
    let multiline_clip = "fn greet() {\n    println!(\"hello spark\");\n}";
    let bookmark_url = sample_web_addr("docs.internal", "/spark/guides/plugins?tab=wasm");
    let history_url = sample_web_addr("rust.internal", "/std/lines#next");
    let bookmark_subtitle = format!("Engineering · {bookmark_url}");

    let mut state = State::default();
    let mut snap = footer_snapshot(vec![
        rich_snapshot_item(
            "clipboard:42",
            "clipboard",
            "fn greet() { …",
            "Terminal · Pinned",
            multiline_clip,
            "Pinned",
        ),
        rich_snapshot_item(
            "snippets:deploy",
            "plugin",
            "Deploy Check",
            "First line only",
            "Line one\nLine two with ${1:env}\nLine three",
            "Fill…",
        ),
        rich_snapshot_item(
            "bookmarks:Chrome:Default:0",
            "plugin",
            "Spark Docs — Architecture & Plugins",
            &bookmark_subtitle,
            "",
            "Chrome",
        ),
        rich_snapshot_item(
            "browser-history:Arc:Work:3",
            "plugin",
            "Rust std::str::Lines Reference",
            &history_url,
            "",
            "Arc",
        ),
        rich_snapshot_item(
            "dev-json-pretty",
            "plugin",
            "Pretty JSON",
            "{ \"ok\": true, \"items\": [1, 2] }",
            "{\n  \"ok\": true,\n  \"items\": [\n    1,\n    2\n  ]\n}",
            "JSON",
        ),
        rich_snapshot_item(
            "jwt-cert:summary",
            "plugin",
            "HS256 · Valid",
            "sub-123",
            "## JWT\n\n**alg:** HS256\n\n### Payload\n\n```json\n{\n  \"sub\": \"sub-123\"\n}\n```",
            "Valid",
        ),
        rich_snapshot_item(
            "ai:gpt-4o",
            "plugin",
            "ChatGPT: Explain zero-copy lifetimes",
            "Assistant · gpt-4o",
            "Explain zero-copy lifetimes in Rust\nwith a concise two-struct example.",
            "Default",
        ),
    ]);
    snap.trigger_kind = "clipboard".to_string();
    snap.trigger_keyword = "cb".to_string();
    snap.query = "cb ".to_string();
    drop(state.do_apply_search_results(snap));

    // Initial `cb ` entry keeps preview closed (so 1-press Escape exits trigger), while advertising Preview.
    assert!(!state.preview_open);
    assert!(state.selected_can_preview);
    assert!(state.can_preview_right);

    // 1. Clipboard: opening preview (`→` / `⌘P` / Preview button) shows full multiline Rust code + stats + metadata.
    drop(state.preview_selected());
    assert!(state.preview_open);
    assert!(!state.can_preview_right);
    assert!(state.preview_path.is_empty());
    assert_eq!(state.preview_kind, "detail-code");
    assert_eq!(state.preview_language, "rust");
    assert_eq!(state.preview_markdown, multiline_clip);
    let stats: Vec<_> = state
        .preview_entries
        .iter()
        .filter(|e| e.is_dir)
        .map(|e| (e.name.as_str(), e.meta.as_str()))
        .collect();
    assert_eq!(stats[0], ("lines", "3"));
    assert!(
        state
            .preview_entries
            .iter()
            .any(|e| !e.is_dir && e.name == "Source" && e.meta == "Terminal · Pinned")
    );

    // 2. Snippets (template placeholders -> detail-code)
    drop(state.move_down());
    assert!(state.preview_open);
    assert_eq!(state.preview_kind, "detail-code");
    assert_eq!(state.preview_language, "template");
    assert!(state.preview_markdown.contains("Line three"));

    // 3. Bookmarks (unwrapped URL + Browser/Profile/Folder/Host metadata)
    drop(state.move_down());
    assert_eq!(state.preview_kind, "detail-code");
    assert_eq!(state.preview_language, "url");
    assert_eq!(state.preview_markdown, bookmark_url);
    assert!(
        state
            .preview_entries
            .iter()
            .any(|e| !e.is_dir && e.name == "Folder" && e.meta == "Engineering")
    );
    assert!(
        state
            .preview_entries
            .iter()
            .any(|e| !e.is_dir && e.name == "Host" && e.meta == "docs.internal")
    );

    // 4. Browser history
    drop(state.move_down());
    assert_eq!(state.preview_kind, "detail-code");
    assert_eq!(state.preview_language, "url");
    assert!(state.preview_markdown.contains("#next"));

    // 5. Devtools Pretty JSON
    drop(state.move_down());
    assert_eq!(state.preview_kind, "detail-code");
    assert_eq!(state.preview_language, "json");
    assert_eq!(compute_text_stats(&state.preview_markdown).0, 7);

    // 6. JWT-Cert Markdown
    drop(state.move_down());
    assert_eq!(state.preview_kind, "detail-markdown");
    assert_eq!(state.preview_language, "jwt");
    assert!(state.preview_markdown.contains("### Payload"));

    // 7. AI multiline prompt
    drop(state.move_down());
    assert_eq!(state.preview_kind, "detail-text");
    assert_eq!(state.preview_language, "prompt");
    assert!(state.preview_markdown.contains("two-struct example."));
    assert!(
        state
            .preview_entries
            .iter()
            .any(|e| !e.is_dir && e.name == "Model" && e.meta == "gpt-4o")
    );
}

#[test]
fn close_preview_and_step_back_work_for_non_file_previewable_items() {
    let mut state = State::default();
    let mut snap = footer_snapshot(vec![rich_snapshot_item(
        "clipboard:9",
        "clipboard",
        "Hello",
        "Notes",
        "Hello\nMultiline\nWorld",
        "",
    )]);
    snap.trigger_kind = "clipboard".to_string();
    snap.trigger_keyword = "cb".to_string();
    snap.query = "cb ".to_string();
    drop(state.do_apply_search_results(snap));
    drop(state.preview_selected());
    assert!(state.preview_open);
    assert!(!state.can_preview_right);

    // Closing via step_back (status bar Close button) closes the split pane without clearing query.
    drop(state.step_back());
    assert!(!state.preview_open);
    assert!(state.preview_kind.is_empty());
    assert!(state.can_preview_right);
    assert_eq!(state.query, "cb ");

    // Decoded JWT items auto-open the split preview directly, and `close-preview` closes cleanly.
    let mut jwt_snap = footer_snapshot(vec![rich_snapshot_item(
        "jwt-cert:summary",
        "plugin",
        "HS256 · Valid",
        "sub-123",
        "## JWT\n\n**alg:** HS256",
        "Valid",
    )]);
    jwt_snap.trigger_kind = "jwt-cert".to_string();
    jwt_snap.trigger_keyword = "jwt".to_string();
    jwt_snap.query = "jwt eyJ".to_string();
    drop(state.do_apply_search_results(jwt_snap));
    assert!(state.preview_open);
    assert_eq!(state.preview_kind, "detail-markdown");
    state.run_command("close-preview".to_string());
    assert!(!state.preview_open);
    assert!(state.preview_markdown.is_empty());
}

#[test]
fn clicking_file_breadcrumb_sets_preview_open_and_reloads_preview_snapshot() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::install();
    let root = TestTemp::new("spark-crumb-reload");
    let first = root.path().join("alpha.rs");
    let second = root.path().join("beta.rs");
    std::fs::write(&first, "pub fn alpha() -> u32 { 1 }\n").unwrap();
    std::fs::write(&second, "pub fn beta() -> u32 { 2 }\n").unwrap();
    let first_path = first.to_string_lossy().into_owned();
    let second_path = second.to_string_lossy().into_owned();

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![
        footer_item("f1", "file", "open_path", &first_path, true, true, ""),
        footer_item("f2", "file", "open_path", &second_path, true, true, ""),
    ]));
    let mut loaded = None;
    for _ in 0..4 {
        state.preview_open = false;
        let leap_future = state.open_breadcrumb_path(second_path.clone());
        assert_eq!(state.selected_index, 1);
        assert!(state.preview_open);
        assert!(state.preview_loading);
        assert_eq!(state.preview_path, second_path);
        match rt.block_on(leap_future) {
            crate::runtime_bridge::LeapOutcome::Preview(snap) if !snap.stale => {
                loaded = Some(snap);
                break;
            }
            crate::runtime_bridge::LeapOutcome::Preview(_) => continue,
            other => panic!("expected LeapOutcome::Preview, got {other:?}"),
        }
    }
    state.apply_preview(loaded.expect("breadcrumb preview snapshot should load"));
    assert!(state.preview_open);
    assert!(!state.preview_loading);
    assert!(state.preview_markdown.contains("pub fn beta()"));
}

#[test]
fn empty_drill_and_stub_rows_are_not_treated_as_rich_previews() {
    let mut drill = DisplayItem {
        id: "clipboard:root".to_string(),
        kind: "clipboard".to_string(),
        primary_action: "complete_query".to_string(),
        subtitle: "Browse clipboard history".to_string(),
        ..DisplayItem::default()
    };
    assert!(!can_rich_preview_item(&drill));
    assert!(build_rich_item_preview(&drill).is_none());

    drill.primary_action = "paste_text".to_string();
    drill.subtitle.clear();
    assert!(!can_rich_preview_item(&drill));
}
