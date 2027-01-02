use super::super::*;

#[test]
fn toggle_checkbox_handles_dash_asterisk_plus_indentation_uppercase_and_crlf() {
    let doc = "# Tasks\n- [ ] Write store\n  * [x] Sync notes\n\t- [X] Verify ETag\n> + [ ] Quoted plus\n- [x]nospace\nPlain line\n";
    let step1 = toggle_checkbox_at_line(doc, 1);
    let step2 = toggle_checkbox_at_line(&step1, 2);
    let step3 = toggle_checkbox_at_line(&step2, 3);
    let step4 = toggle_checkbox_at_line(&step3, 4);
    assert_eq!(
        step4,
        "# Tasks\n- [x] Write store\n  * [ ] Sync notes\n\t- [ ] Verify ETag\n> + [x] Quoted plus\n- [x]nospace\nPlain line\n"
    );

    for untouched_idx in [0, 5, 6, 99] {
        assert_eq!(toggle_checkbox_at_line(&step4, untouched_idx), step4);
    }

    let crlf = "- [ ] Windows line\r\n* [x] Done";
    assert_eq!(
        toggle_checkbox_at_line(crlf, 0),
        "- [x] Windows line\r\n* [x] Done"
    );
    assert_eq!(
        toggle_checkbox_at_line(crlf, 1),
        "- [ ] Windows line\r\n* [ ] Done"
    );
}

#[test]
fn extract_tags_supports_nested_and_cjk_while_ignoring_headings_urls_code_and_hex_colors() {
    let md = "\
# Main Heading
## Subheading
Capture #idea, #Project/Q1-2027, and Chinese #待办（以及 #工作/周报）。
Ignore colors like #fff, #1e8241, #FF5733, #00112233, and issue #404!
Ignore URLs https://example.com/docs#install and paths /etc/hosts#anchor or foo/#bar.
Ignore inline `#inline_code_tag` and duplicate #IDEA.
```rust
// #inside_fenced_code_block
let color = \"#abcdef\";
```
~~~bash
# shell comment #not_a_tag
~~~
Final (#trailing_tag)
";
    assert_eq!(
        extract_tags(md),
        vec![
            "idea".to_string(),
            "project/q1-2027".to_string(),
            "待办".to_string(),
            "工作/周报".to_string(),
            "trailing_tag".to_string(),
        ]
    );
}

#[test]
fn compute_stats_counts_cjk_chars_latin_words_wpm_boundaries_and_checklist_items() {
    assert_eq!(compute_stats(""), NoteStats::default());

    let content = "\
# Sprint Plan
今天完成 WebDAV 同步 don't clobber!
- [x] Implement NotesStore
- [x] Add SHA256 digest
- [ ] ETag 412 merge
* [ ] Debounce 15s
- [ ] UI polish
```markdown
- [ ] Code block example must not count as a real task
```
";
    let stats = compute_stats(content);
    assert_eq!(stats.line_count, 10);
    assert_eq!(stats.completed_tasks, 2);
    assert_eq!(stats.open_tasks, 3);
    assert_eq!(stats.total_tasks(), 5);
    assert_eq!(stats.tasks_label().as_deref(), Some("2/5 tasks"));
    assert_eq!(stats.reading_time_mins, 1);

    // Checking a checkbox (`[ ]` -> `[x]`) must NOT inflate word_count with `"x"`.
    let before = compute_stats("- [ ] Buy coffee\n");
    let after = compute_stats("- [x] Buy coffee\n");
    assert_eq!(before.word_count, 2);
    assert_eq!(after.word_count, 2);

    // 200-word vs 201-word boundary at 200 WPM.
    let w200 = compute_stats(&vec!["word"; 200].join(" "));
    assert_eq!(w200.word_count, 200);
    assert_eq!(w200.reading_time_secs, 60);
    assert_eq!(w200.reading_time_mins, 1);

    let w201 = compute_stats(&vec!["word"; 201].join(" "));
    assert_eq!(w201.word_count, 201);
    assert_eq!(w201.reading_time_secs, 61);
    assert_eq!(w201.reading_time_mins, 2);

    let mixed = compute_stats("简单 好看 fast");
    assert_eq!(mixed.word_count, 5);
    assert_eq!(mixed.char_count, 10);
}

#[test]
fn extract_title_and_preview_strips_leads_skips_fences_falls_back_to_stem_and_truncates_cjk() {
    assert_eq!(
        extract_title_and_preview("scratchpad.md", "###   \n```rust\nlet x = 1;\n```\n"),
        ("scratchpad".to_string(), String::new())
    );

    let md = "```sh\necho skip\n```\n- [x] Ship Quick Notes\n> First line\n* Second line\n";
    assert_eq!(
        extract_title_and_preview("todo.md", md),
        (
            "Ship Quick Notes".to_string(),
            "First line Second line".to_string()
        )
    );

    let long_body = format!("# 标题\n\n{}\n", "跨设备笔记同步测试".repeat(25));
    let (title, preview) = extract_title_and_preview("cjk.md", &long_body);
    assert_eq!(title, "标题");
    assert!(preview.ends_with('…'), "{preview}");
    assert_eq!(preview.chars().count(), 161);
}
