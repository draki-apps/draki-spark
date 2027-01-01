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

fn pill(query: &str) -> crate::runtime_bridge::TriggerPresentation {
    let _guard = crate::runtime_bridge::launcher_test_guard();
    crate::runtime_bridge::lookup_trigger_meta(query)
}

#[test]
fn browser_history_trigger_is_its_own_pill() {
    let pill = pill("hist notes");
    assert_eq!(pill.kind, "browser-history");
    assert_eq!(pill.label, "Browser History");
    assert_eq!(pill.keyword, "hist");
    assert_eq!(pill.icon_key, "globe");
    assert_eq!(pill.tone, "cyan");
    assert!(pill.placeholder.to_ascii_lowercase().contains("history"));
}

#[test]
fn quicklink_window_menu_and_buffer_triggers_have_their_own_pills() {
    let quick = pill("ql crates");
    assert_eq!(quick.kind, "quicklinks");
    assert_eq!(quick.label, "Quicklinks");
    assert_eq!(quick.icon_key, "globe");
    assert_eq!(quick.tone, "blue");

    let windows = pill("win Safari");
    let menu = pill("menu Save");
    let window = pill("wm left");
    if cfg!(target_os = "macos") {
        assert_eq!(windows.kind, "window-switcher");
        assert_eq!(windows.label, "Window Switcher");
        assert_eq!(windows.icon_key, "display");
        assert_eq!(windows.tone, "blue");

        assert_eq!(menu.kind, "menu-bar");
        assert_eq!(menu.label, "Menu Bar Search");
        assert_eq!(menu.icon_key, "command");
        assert_eq!(menu.tone, "purple");

        assert_eq!(window.kind, "window-manager");
        assert_eq!(window.label, "Window Management");
        assert_eq!(window.icon_key, "display");
        assert_ne!(window.kind, windows.kind);
    } else {
        // macOS-only AX plugins declare `enabled_on = ["macos"]` and stay off by default elsewhere.
        assert_eq!(windows.kind, "none");
        assert_eq!(menu.kind, "none");
        assert_eq!(window.kind, "none");
    }

    let buffer = pill("buf notes");
    assert_eq!(buffer.kind, "buffer");
    assert_eq!(buffer.label, "Buffer");
    assert_eq!(buffer.keyword, "buf");
    assert_eq!(buffer.icon_key, "stack");
    assert_eq!(buffer.tone, "orange");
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
    let case_pill = pill("case helloWorld");
    assert_eq!(case_pill.kind, "case-converter");
    assert_eq!(case_pill.label, "Case Converter");
    assert_eq!(case_pill.keyword, "case");
    assert_eq!(case_pill.icon_key, "code");
    assert_eq!(case_pill.tone, "cyan");
    assert!(case_pill.placeholder.contains("helloWorld"));

    let color = pill("color #006CEC");
    assert_eq!(color.kind, "color-picker");
    assert_eq!(color.label, "Color Picker");
    assert_eq!(color.icon_key, "palette");
    assert_eq!(color.tone, "pink");

    let grep = pill("RG TODO");
    assert_eq!(grep.kind, "live-grep");
    assert_eq!(grep.label, "Live Grep");
    assert_eq!(grep.keyword, "RG");
    assert_eq!(grep.icon_key, "search");
    assert_eq!(grep.tone, "orange");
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
    let hash = pill("hash notes");
    assert_eq!(hash.kind, "hash-tools");
    assert_eq!(hash.label, "Hash & Base64");
    assert_eq!(hash.keyword, "hash");
    assert_eq!(hash.icon_key, "hash");
    assert_eq!(hash.tone, "purple");

    let encoded = pill("b64 hello");
    assert_eq!(encoded.kind, hash.kind);
    assert_eq!(encoded.label, hash.label);
    assert_eq!(encoded.keyword, "b64");
    assert_eq!(encoded.tone, hash.tone);

    let archive = pill("zip folder");
    assert_eq!(archive.kind, "archive-compress");
    assert_eq!(archive.label, "Archive & Compress");
    assert_eq!(archive.icon_key, "archive");
    assert_eq!(archive.tone, "orange");

    let top = pill("top cpu");
    assert_eq!(top.kind, "process-manager");
    assert_eq!(top.label, "Process Manager");
    assert_eq!(top.icon_key, "process");
    assert_eq!(top.tone, "red");
    assert_ne!(top.kind, hash.kind);
}

#[test]
fn builtin_provider_triggers_have_their_own_pills() {
    let rows = [
        ("port 3000", "port-killer", "Port Killer", "network", "red"),
        ("tab docs", "browser-tabs", "Browser Tabs", "globe", "blue"),
        ("qr", "qr-code", "QR Code", "qrcode", "green"),
        ("dk ps", "docker-manager", "Docker", "terminal", "cyan"),
        ("k8s pods", "k8s-manager", "Kubernetes", "terminal", "blue"),
        ("ssh web", "ssh-connect", "SSH Connect", "terminal", "cyan"),
        (
            "crate tokio",
            "pkg-registry",
            "Package Registry",
            "package",
            "orange",
        ),
        (
            "npm react",
            "pkg-registry",
            "Package Registry",
            "package",
            "orange",
        ),
        ("clip", "web-clipper", "Web Clipper", "globe", "green"),
        ("otp github", "totp-vault", "TOTP Vault", "key", "purple"),
        ("jwt eyJ", "jwt-cert", "JWT & Certificates", "key", "purple"),
        ("img scan", "image-tools", "Image Tools", "image", "orange"),
        ("pdf merge", "pdf-tools", "PDF Tools", "file", "red"),
        ("ocr screen", "ocr-qr", "OCR & QR", "scan", "green"),
        ("gpt hi", "ai", "AI Chat & Models", "sparkle", "green"),
    ];
    let mut kinds = Vec::new();
    for (query, kind, label, icon, tone) in rows {
        let resolved = pill(query);
        assert_eq!(resolved.kind, kind, "{query}");
        assert_eq!(resolved.label, label, "{query}");
        assert_eq!(resolved.icon_key, icon, "{query}");
        assert_eq!(resolved.tone, tone, "{query}");
        assert_eq!(resolved.keyword, query.split_whitespace().next().unwrap());
        assert!(!resolved.placeholder.is_empty(), "{query}");
        kinds.push(kind);
    }
    assert_eq!(
        kinds.iter().filter(|kind| **kind == "pkg-registry").count(),
        2
    );
    assert!(kinds.contains(&"ai"));
    assert_ne!(pill("hello").kind, "files");
    assert_eq!(pill("gg rust").label, "Google");
    assert_eq!(pill("ddg privacy").label, "DuckDuckGo");
    assert_eq!(pill("/tmp/notes").label, "Files");
    assert_eq!(pill("cb ").label, "Clipboard");
}
