use crate::engine::{PreviewEngine, contrast_ratio_rgb};
use crate::generated::page_home;

#[test]
fn stacked_context_switcher_cycles_forward_backward_and_by_id() {
    let mut state = page_home::State::default();
    assert!(state.has_mode_pills);
    assert!(state.has_three_mode_pills);
    assert_eq!(state.mode_pills.len(), 4);
    assert_eq!(state.mode_count_label, "4 tools");
    assert!(state.mode_pills[0].active);

    // Cycle Tab ⇄ forward across Finder context ring: Selection -> Files -> Live Grep -> Crates
    state.cycle_mode_next();
    assert_eq!(state.trigger_key, "files");
    assert_eq!(state.query, "~/projects/spark/");
    assert!(state.mode_pills.iter().any(|p| p.id == "files" && p.active));

    state.cycle_mode_next();
    assert_eq!(state.trigger_key, "rg");
    assert!(!state.items.is_empty());

    state.cycle_mode_prev();
    assert_eq!(state.trigger_key, "files");

    state.select_mode("crate".to_string());
    assert_eq!(state.trigger_key, "crate");

    // Browser context ring
    state.set_context("browser".to_string());
    assert!(state.has_mode_pills);
    state.select_mode("otp".to_string());
    assert_eq!(state.trigger_key, "otp");
}

#[test]
fn quick_notes_browse_tag_filter_and_interactive_capture_work() {
    let mut state = page_home::State::default();

    // Bare `note` and `memo` show scratchpad notes immediately
    state.set_query("note".to_string());
    assert!(state.items.iter().any(|i| i.icon_key == "note"));
    state.set_query("memo ".to_string());
    assert_eq!(state.trigger_key, "memo");
    assert!(state.has_mode_pills);

    // `note #work` filters strictly to #work tagged notes
    state.run_preset("note #work".to_string());
    assert_eq!(state.trigger_key, "note");
    assert_eq!(state.items.len(), 2);
    assert!(state.items.iter().all(|i| i.subtitle.contains("#work")));
    assert!(state.preview_body.contains("WebDAV HTTPS"));

    // `note ship v0.4` offers instant capture at row 0 + matching existing notes, and saves on confirm
    state.run_preset("note ship v0.4".to_string());
    assert!(state.items[0].title.contains("Capture Quick Note"));
    assert!(state.items[0].title.contains("ship v0.4"));
    let count_before = state.items.len();
    assert!(count_before >= 2);
    state.confirm_selected();
    assert!(state.toast.contains("Saved note notes/ship-v0-4.md"));
    assert_eq!(state.query, "note ");
    assert_eq!(state.items[0].title, "ship v0.4");
}

#[test]
fn quick_ai_summarize_fix_and_ollama_model_pinning_work() {
    let mut state = page_home::State::default();

    state.set_query("gpt".to_string());
    assert!(state.items.iter().any(|i| i.title.contains("Summarize")));

    state.run_preset("gpt summarize".to_string());
    assert_eq!(state.trigger_key, "gpt");
    assert!(state.has_mode_pills);
    assert!(state.items[0].title.starts_with("Summary · "));
    assert_eq!(state.items[0].badge, "BYOK · Keychain");

    state.run_preset("gpt fix".to_string());
    assert!(state.items[0].title.contains("Proposed Fix"));
    assert!(state.preview_body.contains("127.0.0.1:8080"));

    // Local Ollama override + model default switch
    state.run_preset("gpt @ollama summarize".to_string());
    assert_eq!(state.items[0].badge, "Local Ollama");

    state.run_preset("gpt ".to_string());
    if let Some(ollama_row) = state
        .items
        .iter()
        .find(|i| i.id == "ai:model:qwen2.5-coder:7b")
        .map(|i| i.id.clone())
    {
        state.select_by_id(ollama_row.clone());
        state.select_by_id(ollama_row);
        assert!(state.toast.contains("qwen2.5-coder:7b"));
    }
}

#[test]
fn equals_calculator_wcag_contrast_and_pinyin_frecency_work() {
    let engine = PreviewEngine::new();

    // `= 128 * 4` evaluates to `512` with `Calculator` trigger & badge
    let (calc_trig, calc_items) = engine.search("= 128 * 4");
    assert_eq!(calc_trig.as_ref().map(|t| t.key.as_str()), Some("calc"));
    assert_eq!(calc_items[0].title, "512");
    assert_eq!(calc_items[0].badge, "Calculator");

    // `#1e293b vs #ffffff` computes real WCAG 2.1 contrast (~14.63:1 AAA Pass)
    let ratio = contrast_ratio_rgb((0x1e, 0x29, 0x3b), (0xff, 0xff, 0xff));
    assert!(ratio > 14.5 && ratio < 14.7, "unexpected ratio {ratio}");
    let (_, contrast_items) = engine.search("#1e293b vs #ffffff");
    assert!(contrast_items[0].title.contains("14.63:1"));
    assert!(contrast_items[0].title.contains("WCAG AAA Pass"));
    assert_eq!(contrast_items[0].swatch_hex, "#1E293B");
    assert_eq!(contrast_items[2].swatch_hex, "#FFFFFF");

    // Pinyin initials (`bj`, `llq`, `wx`) and 2-launch SQLite frecency latch simulation
    let mut state = page_home::State::default();
    state.set_query("bj".to_string());
    assert!(
        state
            .items
            .iter()
            .any(|i| i.title.contains("Quick Notes Scratchpad"))
    );

    state.set_query("wx".to_string());
    assert!(state.items[0].title.contains("WeChat"));
    state.confirm_selected();
    state.confirm_selected();
    assert!(state.items[0].badge.contains("Latched 2x"));
}

#[test]
fn cjk_and_emoji_queries_across_all_new_v04_flows_never_panic() {
    let mut state = page_home::State::default();
    for query in [
        "note \u{1F680} 发布 v0.4 备忘录 #工作 #release",
        "notes #工作 跨平台同步 \u{2728}",
        "memo \u{1F469}\u{200D}\u{1F4BB}\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466} 零崩溃测试",
        "gpt summarize 总结一下 GPUI 跨平台架构 \u{1F525}",
        "gpt fix 修复 UTF-8 切片边界 panic \u{1F41B}",
        "gpt @ollama 用中文解释 WebDAV 冲突安全同步",
        "= 128 * 4",
        "= 微信 + \u{1F680}",
        "#1e293b vs #ffffff",
        "#1e293b vs 颜色测试 \u{1F3A8}",
        "color 蓝 vs 白",
        "rg 跨平台 \u{1F680}",
        "快速笔记",
        "浏览器",
    ] {
        state.set_query(query.to_string());
        assert!(
            !state.items.is_empty(),
            "expected non-empty items for query: {query}"
        );
        state.confirm_selected();
    }
}
