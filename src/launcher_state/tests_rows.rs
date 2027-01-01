#![cfg(test)]
use super::super::*;
use super::tests_support::*;
use super::*;

#[test]
fn file_icon_categories_follow_fastnet_without_changing_icon_key() {
    assert_eq!(file_icon_category("Notes", true), "folder");
    assert_eq!(file_icon_category("/tmp/report.pdf", false), "pdf");
    assert_eq!(file_icon_category("shot.PNG", false), "image");
    assert_eq!(file_icon_category("clip.mp4", false), "video");
    assert_eq!(file_icon_category("song.flac", false), "audio");
    assert_eq!(file_icon_category("pkg.tar.gz", false), "archive");
    assert_eq!(file_icon_category("spec.docx", false), "document");
    assert_eq!(file_icon_category("sheet.xlsx", false), "spreadsheet");
    assert_eq!(file_icon_category("deck.pptx", false), "presentation");
    assert_eq!(file_icon_category("main.rs", false), "code");
    assert_eq!(file_icon_category("readme.md", false), "text");
    assert_eq!(file_icon_category(".env", false), "file");
    assert_eq!(file_icon_category("Makefile", false), "file");
    assert_eq!(
        icon_category_for_item("file", "file", "/tmp/main.rs", "main.rs"),
        "code"
    );
    assert_eq!(
        icon_category_for_item("app", "app", "/Apps/Safari.app", "Safari"),
        ""
    );
}

#[test]
fn browser_history_trigger_is_its_own_pill() {
    let (kind, label, keyword, placeholder) = preview_trigger("bh notes");
    assert_eq!(kind, "history");
    assert_eq!(label, "History");
    assert_eq!(keyword, "bh");
    assert_eq!(placeholder, "Search browser history");
}

#[test]
fn quicklink_window_menu_and_buffer_triggers_have_their_own_pills() {
    let (kind, label, keyword, _) = preview_trigger("ql crates");
    assert_eq!(kind, "quicklink");
    assert_eq!(label, "Quicklink");
    assert_eq!(keyword, "ql");

    let (kind, label, keyword, _) = preview_trigger("win Safari");
    assert_eq!(kind, "windows");
    assert_eq!(label, "Windows");
    assert_eq!(keyword, "win");

    let (kind, label, keyword, _) = preview_trigger("menu Save");
    assert_eq!(kind, "menu");
    assert_eq!(label, "Menu Bar");
    assert_eq!(keyword, "menu");

    let (kind, label, keyword, _) = preview_trigger("wm left");
    assert_eq!(kind, "window");
    assert_eq!(label, "Window");
    assert_eq!(keyword, "wm");

    let (kind, label, keyword, placeholder) = preview_trigger("buf notes");
    assert_eq!(kind, "buffer");
    assert_eq!(label, "Buffer");
    assert_eq!(keyword, "buf");
    assert!(placeholder.to_ascii_lowercase().contains("buffer"));
}

#[test]
fn clipboard_image_rows_keep_path_ocr_preview_and_actions() {
    let mut item = footer_item(
        "clipboard:7",
        "clipboard",
        "paste_text",
        "/tmp/clipboard-images/abc.png",
        true,
        false,
        "",
    );
    item.icon_key = "clipboard".to_string();
    item.preview_text = "Hello Spark\n12×8".to_string();
    item.badge = "OCR".to_string();
    item.title = "Image · Hello Spark".to_string();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![item]));
    let row = &state.items[0];
    assert_eq!(row.icon_key, "clipboard");
    assert_eq!(row.path, "/tmp/clipboard-images/abc.png");
    assert!(row.preview_text.contains("Hello Spark"));
    assert_eq!(row.primary_action, "paste_text");
    assert!(row.can_reveal);
    assert_eq!(state.internal.selected_preview, row.preview_text);
    assert_eq!(state.internal.selected_primary_action, "paste_text");
}

#[test]
fn toggle_buffer_selected_adds_files_and_ignores_other_kinds() {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::clear_file_buffer_for_test();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![footer_item(
        "calc",
        "calc",
        "copy_text",
        "",
        false,
        false,
        "",
    )]));
    let toast = state.status_toast.clone();
    state.toggle_buffer_selected();
    assert_eq!(state.buffer_count, 0);
    assert_eq!(state.status_toast, toast);

    let root = TestTemp::new("spark-page-buffer");
    let file = root.path().join("notes.txt");
    std::fs::write(&file, b"n").unwrap();
    state.apply_search_snapshot(footer_snapshot(vec![footer_item(
        "file",
        "file",
        "open_path",
        file.to_str().unwrap(),
        true,
        true,
        "",
    )]));
    state.toggle_buffer_selected();
    assert_eq!(state.buffer_count, 1);
    assert_eq!(state.status_toast, "Added to buffer (1 files)");
    state.toggle_buffer_selected();
    assert_eq!(state.buffer_count, 0);
    assert_eq!(state.status_toast, "Removed from buffer (0 files)");
}

#[test]
fn case_color_and_grep_triggers_have_their_own_pills() {
    let (kind, label, keyword, placeholder) = preview_trigger("case helloWorld");
    assert_eq!(kind, "case");
    assert_eq!(label, "Case");
    assert_eq!(keyword, "case");
    assert!(placeholder.contains("helloWorld"));

    let (kind, label, keyword, placeholder) = preview_trigger("color #006CEC");
    assert_eq!(kind, "color");
    assert_eq!(label, "Color");
    assert_eq!(keyword, "color");
    assert!(placeholder.contains("#hex"));

    let (kind, label, keyword, placeholder) = preview_trigger("RG TODO");
    assert_eq!(kind, "rg");
    assert_eq!(label, "Grep");
    assert_eq!(keyword, "RG");
    assert!(placeholder.to_ascii_lowercase().contains("file"));
}

#[test]
fn color_swatch_keeps_only_palette_hex() {
    assert_eq!(color_swatch("palette", "#006CEC"), "#006CEC");
    assert_eq!(color_swatch("palette", "  #ec4899  "), "#ec4899");
    assert_eq!(color_swatch("palette", "#006CEC80"), "#006CEC80");
    assert_eq!(color_swatch("palette", "#fff"), "#fff");
    assert_eq!(color_swatch("palette", "blue"), "");
    assert_eq!(color_swatch("palette", "#xyzxyz"), "");
    assert_eq!(color_swatch("folder", "#006CEC"), "");

    let mut item = footer_item("hex", "plugin", "copy_text", "", false, false, "");
    item.icon_key = "palette".to_string();
    item.badge = "#006CEC".to_string();
    let mut state = State::default();
    state.apply_search_snapshot(footer_snapshot(vec![item]));
    assert_eq!(state.items[0].swatch, "#006CEC");
}

#[test]
fn hash_zip_and_top_triggers_have_their_own_pills() {
    let (kind, label, keyword, placeholder) = preview_trigger("hash notes");
    assert_eq!(kind, "hash");
    assert_eq!(label, "Hash");
    assert_eq!(keyword, "hash");
    assert!(placeholder.to_ascii_lowercase().contains("base64"));

    let (kind, label, keyword, _) = preview_trigger("b64 hello");
    assert_eq!(kind, "hash");
    assert_eq!(label, "Hash");
    assert_eq!(keyword, "b64");

    let (kind, label, keyword, _) = preview_trigger("zip folder");
    assert_eq!(kind, "archive");
    assert_eq!(label, "Archive");
    assert_eq!(keyword, "zip");

    let (kind, label, keyword, placeholder) = preview_trigger("top cpu");
    assert_eq!(kind, "top");
    assert_eq!(label, "Processes");
    assert_eq!(keyword, "top");
    assert!(placeholder.to_ascii_lowercase().contains("process"));
}

#[test]
fn builtin_provider_triggers_have_their_own_pills() {
    for (query, kind, label) in [
        ("port 3000", "port", "Ports"),
        ("tab docs", "tabs", "Tabs"),
        ("qr", "qr", "QR Code"),
        ("dk ps", "docker", "Docker"),
        ("k8s pods", "k8s", "Kubernetes"),
        ("ssh web", "ssh", "SSH"),
        ("crate tokio", "crates", "Crates"),
        ("npm react", "npm", "npm"),
        ("clip", "clip", "Clipper"),
        ("otp github", "otp", "2FA / Secrets"),
        ("jwt eyJ", "jwt", "JWT / Cert"),
        ("img scan", "image", "Image & Scan"),
        ("pdf merge", "pdf", "PDF"),
        ("ocr screen", "ocr", "OCR & QR"),
    ] {
        let (resolved, resolved_label, keyword, placeholder) = preview_trigger(query);
        assert_eq!(resolved, kind, "{query}");
        assert_eq!(resolved_label, label, "{query}");
        assert_eq!(keyword, query.split_whitespace().next().unwrap());
        assert!(!placeholder.is_empty(), "{query}");
    }
}
