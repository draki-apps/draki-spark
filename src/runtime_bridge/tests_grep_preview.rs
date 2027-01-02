use std::path::Path;

use super::grep_preview::{
    CONTEXT_AFTER, CONTEXT_BEFORE, GrepMatchOptions, MATCH_LEFT_CONTEXT, MAX_LINE_CHARS,
    build_grep_lines, build_grep_lines_with_options, build_grep_preview, load_grep_preview_async,
    parse_grep_item_id,
};

#[test]
fn parses_unix_windows_and_colon_paths_and_rejects_invalid_ids() {
    assert_eq!(
        parse_grep_item_id("live-grep:/tmp/src/main.rs:42:9"),
        Some(("/tmp/src/main.rs".into(), 42, 9))
    );
    assert_eq!(
        parse_grep_item_id("live-grep:C:\\repo\\main.rs:12:3"),
        Some(("C:\\repo\\main.rs".into(), 12, 3))
    );
    assert_eq!(
        parse_grep_item_id("live-grep:/tmp/a:b/main.rs:7:2"),
        Some(("/tmp/a:b/main.rs".into(), 7, 2))
    );
    assert_eq!(parse_grep_item_id("live-grep:/tmp/a.rs:0:1"), None);
    assert_eq!(parse_grep_item_id("live-grep::1:1"), None);
    assert_eq!(parse_grep_item_id("live-grep:/tmp/a.rs:1:x"), None);
    assert_eq!(parse_grep_item_id("live-grep:hint:usage"), None);
    assert_eq!(parse_grep_item_id("files:/tmp/main.rs"), None);
}

#[test]
fn builds_dedented_context_window_and_highlights_every_matched_span() {
    let lines = vec![
        "    fn alpha() {",
        "        let foo = foo_bar();",
        "        println!(\"{foo}\");",
        "    }",
    ];
    // Second `foo` starts at 1-based col 19 (0-based 18); common_indent = 4 -> 0-based col 14.
    let built = build_grep_lines(&lines, 2, 19, "FOO", false);
    assert_eq!(built.len(), 4);
    assert_eq!(built[0].before, "fn alpha() {");
    assert!(built[0].matched.is_empty());
    assert!(!built[0].is_match);

    assert!(built[1].is_match);
    assert_eq!(built[1].line_no, "2");
    assert_eq!(
        built[1].before,
        "\u{00A0}\u{00A0}\u{00A0}\u{00A0}let foo = "
    );
    assert_eq!(built[1].matched, "foo");
    assert_eq!(built[1].after, "_bar();");
    let matched_spans: Vec<_> = built[1]
        .segments
        .iter()
        .filter(|seg| seg.is_match)
        .map(|seg| seg.text.as_str())
        .collect();
    assert_eq!(matched_spans, vec!["foo", "foo"]);

    assert!(!built[2].is_match);
    assert_eq!(
        built[2].before,
        "\u{00A0}\u{00A0}\u{00A0}\u{00A0}println!(\"{"
    );
    assert_eq!(built[2].matched, "foo");
    assert_eq!(built[2].after, "}\");");

    assert_eq!(built[3].before, "}");
    assert!(built[3].matched.is_empty());
}

#[test]
fn honors_grep_regex_and_grep_word_flags_plus_inline_rg_flags() {
    const {
        assert!(MAX_LINE_CHARS >= 58);
    }

    // 1. `grep_word = true` matches standalone `foo` only, skipping `foo_bar`.
    let line = "let foo = foo_bar(foo);";
    let word_only = build_grep_lines_with_options(
        &[line],
        1,
        5,
        "foo",
        GrepMatchOptions::new(false, true, true),
    );
    let hits: Vec<_> = word_only[0]
        .segments
        .iter()
        .filter(|s| s.is_match)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(hits, vec!["foo", "foo"]);
    assert_eq!(
        word_only[0]
            .segments
            .iter()
            .map(|s| (s.text.as_str(), s.is_match))
            .collect::<Vec<_>>(),
        vec![
            ("let ", false),
            ("foo", true),
            (" = foo_bar(", false),
            ("foo", true),
            (");", false),
        ]
    );

    // 2. `grep_regex = false` (`--fixed-strings`) escapes regex metacharacters like `.` and `+`.
    let dot_line = "v1.2 and v1x2";
    let fixed = build_grep_lines_with_options(
        &[dot_line],
        1,
        1,
        "v1.2",
        GrepMatchOptions::new(true, false, false),
    );
    let fixed_hits: Vec<_> = fixed[0]
        .segments
        .iter()
        .filter(|s| s.is_match)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(fixed_hits, vec!["v1.2"]);

    // 3. `grep_regex = true` matches full regex expressions across multiple spans.
    let regex_built = build_grep_lines_with_options(
        &[dot_line],
        1,
        1,
        r"v1.2",
        GrepMatchOptions::new(true, false, true),
    );
    let regex_hits: Vec<_> = regex_built[0]
        .segments
        .iter()
        .filter(|s| s.is_match)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(regex_hits, vec!["v1.2", "v1x2"]);

    // 4. Inline flags typed in query (`-t rs -w fn\s+\w+`) strip flags and highlight regex match.
    let fn_line = "pub fn build_grep_preview() {}";
    let inline = build_grep_lines_with_options(
        &[fn_line],
        1,
        5,
        r"-t rs -w fn\s+\w+",
        GrepMatchOptions::default(),
    );
    assert_eq!(inline[0].matched, "fn build_grep_preview");
}

#[test]
fn windows_long_lines_to_max_chars_and_never_clips_wide_matched_tokens() {
    let needle = "PreemptingHotkeyBackend";
    let line = format!("{}{needle}{}", "a".repeat(70), "b".repeat(50));
    let built = build_grep_lines(&[line.as_str()], 1, 71, needle, true);
    assert_eq!(built.len(), 1);
    let expected_after = MAX_LINE_CHARS - MATCH_LEFT_CONTEXT - needle.len();
    assert_eq!(
        built[0].before,
        format!("…{}", "a".repeat(MATCH_LEFT_CONTEXT))
    );
    assert_eq!(built[0].matched, needle);
    assert_eq!(built[0].after, format!("{}…", "b".repeat(expected_after)));

    // Wide regex match exceeding MAX_LINE_CHARS stays unclipped.
    let wide_token = format!("start_{}_end", "x".repeat(MAX_LINE_CHARS + 6));
    let wide_line = format!("prefix {wide_token} suffix");
    let wide_built = build_grep_lines(&[wide_line.as_str()], 1, 8, r"start_x+_end", true);
    assert_eq!(wide_built[0].matched, wide_token);
}

#[test]
fn handles_empty_input_regex_spans_tabs_and_window_bounds() {
    assert!(build_grep_lines(&[], 1, 1, "foo", false).is_empty());

    let regex_lines = ["\tlet alpha_beta = 1;", "", "\t\tlet gamma = 2;"];
    let built = build_grep_lines(&regex_lines, 1, 9, "alpha.*beta", false);
    assert_eq!(built[0].before, "let ");
    assert_eq!(built[0].matched, "alpha_beta");
    assert_eq!(built[0].after, " = 1;");
    assert_eq!(
        built[2].before,
        "\u{00A0}\u{00A0}\u{00A0}\u{00A0}let gamma = 2;"
    );

    let many: Vec<String> = (1..=40).map(|n| format!("line {n}")).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    let window = build_grep_lines(&refs, 20, 1, "line 20", true);
    assert_eq!(window.len(), CONTEXT_BEFORE + CONTEXT_AFTER + 1);
    assert_eq!(window.first().unwrap().line_no, "10");
    assert_eq!(window.last().unwrap().line_no, "38");

    assert!(
        build_grep_preview(
            Path::new("/nonexistent/spark-grep-missing.rs"),
            1,
            1,
            "x",
            false
        )
        .is_none()
    );
}

#[test]
fn empty_path_or_zero_line_returns_stale_preview() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let empty_path = rt.block_on(load_grep_preview_async(
        "   ".into(),
        1,
        1,
        "x".into(),
        GrepMatchOptions::default(),
    ));
    assert!(empty_path.stale);
    let zero_line = rt.block_on(load_grep_preview_async(
        "/tmp/a.rs".into(),
        0,
        1,
        "x".into(),
        GrepMatchOptions::default(),
    ));
    assert!(zero_line.stale);
}
