#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use super::*;

#[test]
fn path_breadcrumbs_split_directories_and_collapse_the_middle() {
    let crumbs = build_path_breadcrumbs("~/draki-spark/crates/spark-core", false);
    let labels: Vec<_> = crumbs.iter().map(|crumb| crumb.label.as_str()).collect();
    assert_eq!(labels, ["~", "draki-spark", "crates", "spark-core"]);
    assert_eq!(crumbs[0].path, "~/");
    assert_eq!(crumbs[1].path, "~/draki-spark/");
    assert_eq!(crumbs[2].path, "~/draki-spark/crates/");
    assert_eq!(crumbs[3].path, "~/draki-spark/crates/spark-core/");

    let file = build_path_breadcrumbs("~/draki-spark/README.md", true);
    assert_eq!(file[1].path, "~/draki-spark/");
    assert_eq!(file[2].path, "~/draki-spark/README.md");
    assert!(!file[2].path.ends_with('/'));

    let long = build_path_breadcrumbs("~/a/b/c/d/e", false);
    let labels: Vec<_> = long.iter().map(|crumb| crumb.label.as_str()).collect();
    assert_eq!(labels, ["~", "…", "d", "e"]);
    assert!(long[1].path.is_empty());
    assert_eq!(long[2].path, "~/a/b/c/d/");
    assert_eq!(long[3].path, "~/a/b/c/d/e/");

    let absolute = build_path_breadcrumbs("/usr/local/share/man/man1/ls.1", true);
    let labels: Vec<_> = absolute.iter().map(|crumb| crumb.label.as_str()).collect();
    assert_eq!(labels, ["/", "…", "man1", "ls.1"]);
    assert_eq!(absolute[2].path, "/usr/local/share/man/man1/");
    assert_eq!(absolute[3].path, "/usr/local/share/man/man1/ls.1");

    assert_eq!(build_path_breadcrumbs("~/", false)[0].path, "~/");
    assert_eq!(build_path_breadcrumbs("/", false)[0].path, "/");
}

#[test]
fn path_breadcrumbs_follow_selection_and_file_preview() {
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![footer_item(
        "dir",
        "folder",
        "open_path",
        "/tmp/draki-spark/crates/spark-core",
        true,
        true,
        "/tmp/draki-spark/crates/spark-core/",
    )]));
    let labels: Vec<_> = state
        .path_breadcrumbs
        .iter()
        .map(|crumb| crumb.label.as_str())
        .collect();
    assert_eq!(labels, ["/", "…", "crates", "spark-core"]);
    assert!(state.path_breadcrumbs.last().unwrap().path.ends_with('/'));

    state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
        stale: false,
        path: "/tmp/draki-spark/crates/spark-core/lib.rs".to_string(),
        name: "lib.rs".to_string(),
        kind: "code".to_string(),
        language: "rust".to_string(),
        summary: String::new(),
        markdown: String::new(),
        entries: Vec::new(),
        truncated: false,
        ..crate::runtime_bridge::PreviewSnapshot::stale()
    });
    let labels: Vec<_> = state
        .path_breadcrumbs
        .iter()
        .map(|crumb| crumb.label.as_str())
        .collect();
    assert_eq!(labels, ["/", "…", "spark-core", "lib.rs"]);
    assert_eq!(
        state.path_breadcrumbs[2].path,
        "/tmp/draki-spark/crates/spark-core/"
    );
    assert_eq!(
        state.path_breadcrumbs[3].path,
        "/tmp/draki-spark/crates/spark-core/lib.rs"
    );
}

#[test]
fn open_breadcrumb_path_selects_a_visible_file() {
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![
        footer_item(
            "dir",
            "folder",
            "open_path",
            "/tmp/docs",
            true,
            true,
            "/tmp/docs/",
        ),
        footer_item(
            "file",
            "file",
            "open_path",
            "/tmp/docs/notes.txt",
            true,
            true,
            "",
        ),
    ]));
    let future = state.open_breadcrumb_path("/tmp/docs/notes.txt".to_string());
    assert_eq!(state.selected_index, 1);
    assert_eq!(state.selected_path, "/tmp/docs/notes.txt");
    assert!(state.preview_open);
    assert_eq!(
        state.path_breadcrumbs.last().unwrap().path,
        "/tmp/docs/notes.txt"
    );
    drop(future);
}

#[test]
fn selecting_qr_item_auto_opens_in_window_image_preview() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State::default();
    let mut qr = footer_item(
        "qr-code:1",
        "file",
        "plugin",
        "/tmp/spark-qr.png",
        true,
        true,
        "",
    );
    qr.icon_key = "qrcode".to_string();
    qr.title = "QR Code · example.com".to_string();
    let future = state.do_apply_search_results(footer_snapshot(vec![qr]));
    assert!(state.preview_open);
    assert_eq!(state.preview_kind, "image");
    assert_eq!(state.preview_image_path, "/tmp/spark-qr.png");
    drop(future);
}

#[test]
fn rich_preview_fields_follow_the_snapshot_and_pages_clamp() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let mut state = State {
        preview_open: true,
        ..State::default()
    };
    state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
        stale: false,
        path: "/tmp/deck.pdf".to_string(),
        name: "deck.pdf".to_string(),
        kind: "pdf".to_string(),
        language: String::new(),
        summary: "12 pages".to_string(),
        markdown: String::new(),
        entries: Vec::new(),
        grep_lines: Vec::new(),
        truncated: false,
        image_path: "/tmp/spark/previews/deck-1.png".to_string(),
        width: 1920,
        height: 1080,
        page: 1,
        page_count: 3,
        duration_ms: 16_000,
    });
    assert_eq!(state.preview_image_path, "/tmp/spark/previews/deck-1.png");
    assert_eq!(state.preview_width, 1920);
    assert_eq!(state.preview_height, 1080);
    assert_eq!(state.preview_page, 1);
    assert_eq!(state.preview_page_count, 3);
    assert_eq!(state.internal.preview_duration_ms, 16_000);
    assert_eq!(state.preview_duration_label, "0:16");

    drop(state.step_preview_page(-1));
    assert_eq!(state.preview_page, 1);
    drop(state.step_preview_page(1));
    assert_eq!(state.preview_page, 2);
    drop(state.step_preview_page(1));
    assert_eq!(state.preview_page, 3);
    drop(state.step_preview_page(1));
    assert_eq!(state.preview_page, 3);
    drop(state.step_preview_page(-1));
    assert_eq!(state.preview_page, 2);
}

#[test]
fn clipboard_png_preview_keeps_the_image_and_ocr_text() {
    let root = TestTemp::new("spark-clip-preview");
    let png = root.path().join("shot.png");
    std::fs::write(&png, b"png").unwrap();
    let path = png.to_string_lossy().into_owned();
    let mut state = State {
        selected_kind: "clipboard".to_string(),
        selected_path: path.clone(),
        preview_open: true,
        ..State::default()
    };
    state.internal.selected_preview = "Hello Spark".to_string();
    state.apply_preview(crate::runtime_bridge::PreviewSnapshot {
        stale: false,
        path: path.clone(),
        name: "shot.png".to_string(),
        kind: "image".to_string(),
        language: String::new(),
        summary: String::new(),
        markdown: String::new(),
        entries: Vec::new(),
        grep_lines: Vec::new(),
        truncated: false,
        image_path: path.clone(),
        width: 12,
        height: 8,
        page: 0,
        page_count: 0,
        duration_ms: 0,
    });
    assert_eq!(state.preview_image_path, path);
    assert_eq!(state.preview_kind, "image");
    assert_eq!(state.preview_markdown, "Hello Spark");
    assert_eq!(state.can_quick_look, cfg!(target_os = "macos"));
    assert!(preview_sync::quick_look_supported_on_os(
        "macos", true, true
    ));
    assert!(!preview_sync::quick_look_supported_on_os(
        "macos", false, true
    ));
    assert!(!preview_sync::quick_look_supported_on_os(
        "macos", true, false
    ));
    assert!(!preview_sync::quick_look_supported_on_os(
        "linux", true, true
    ));
    assert!(!preview_sync::quick_look_supported_on_os(
        "windows", true, true
    ));

    state.clear_preview();
    assert!(!state.can_quick_look);
}

#[test]
fn quick_look_selected_ignores_non_files_and_emits_real_files() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    let _ = crate::runtime_bridge::take_quick_look_log();
    let mut state = State {
        selected_kind: "calc".to_string(),
        ..State::default()
    };
    state.quick_look_selected();
    assert!(crate::runtime_bridge::take_quick_look_log().is_empty());

    let root = TestTemp::new("spark-ql-page");
    let file = root.path().join("notes.txt");
    let previewed = root.path().join("previewed.md");
    std::fs::write(&file, b"hi").unwrap();
    std::fs::write(&previewed, b"# doc").unwrap();
    let canonical_file = file.canonicalize().unwrap().to_string_lossy().into_owned();
    let canonical_previewed = previewed
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    // Closed preview must ignore a stale `preview_path` when a folder is selected.
    state.selected_kind = "folder".to_string();
    state.selected_path = root.path().to_string_lossy().into_owned();
    state.preview_open = false;
    state.preview_path = previewed.to_string_lossy().into_owned();
    state.quick_look_selected();
    assert!(crate::runtime_bridge::take_quick_look_log().is_empty());

    // Open preview overrides the selected folder with `preview_path`.
    state.preview_open = true;
    state.quick_look_selected();
    assert_eq!(
        crate::runtime_bridge::take_quick_look_log(),
        vec![canonical_previewed]
    );

    // Closed preview falls back to `selected_path` when a real file is selected.
    state.preview_open = false;
    state.selected_kind = "file".to_string();
    state.selected_path = file.to_string_lossy().into_owned();
    state.quick_look_selected();
    assert_eq!(
        crate::runtime_bridge::take_quick_look_log(),
        vec![canonical_file]
    );
}
