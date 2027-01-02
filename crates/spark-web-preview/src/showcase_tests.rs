use crate::engine::{PreviewEngine, contrast_ratio_rgb};
use crate::generated::page_home;

#[test]
fn context_switcher_cycles_forward_backward_wraps_and_selects_by_id() {
    fn assert_flat_ring(state: &page_home::State, expected_ids: &[&str], active_id: &str) {
        let ids: Vec<&str> = state.mode_pills.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, expected_ids);
        assert!(state.has_mode_pills);
        assert_eq!(
            state.mode_count_label,
            format!("{} tools", expected_ids.len())
        );
        let active_ids: Vec<&str> = state
            .mode_pills
            .iter()
            .filter(|p| p.active)
            .map(|p| p.id.as_str())
            .collect();
        assert_eq!(active_ids, vec![active_id]);
    }

    let mut state = page_home::State::default();
    assert_flat_ring(&state, &["ctx", "files", "rg", "crate"], "ctx");

    // Cycle Tab ⇄ forward onto the stationary flat directory ring (`files` -> `rg` -> `crate` -> `zip`)
    state.cycle_mode_next();
    assert_eq!(state.trigger_key, "files");
    assert_eq!(state.query, "~/projects/spark/");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "files");

    // Wrap backward from index 0 (`files`) to tail (`zip`), then wrap forward back to `files`
    state.cycle_mode_prev();
    assert_eq!(state.trigger_key, "zip");
    assert_eq!(state.query, "zip ");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "zip");

    state.cycle_mode_next();
    assert_eq!(state.trigger_key, "files");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "files");

    state.cycle_mode_next();
    assert_eq!(state.trigger_key, "rg");
    assert_eq!(state.trigger_label, "Live Grep");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "rg");

    state.cycle_mode_prev();
    assert_eq!(state.trigger_key, "files");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "files");

    // Selecting a mode resets row selection and Vim normal mode, and updates toast
    state.move_down();
    state.enter_normal();
    assert_eq!(state.selected_idx, 1);
    assert!(state.vim_normal);

    state.select_mode("crate".to_string());
    assert_eq!(state.trigger_key, "crate");
    assert_eq!(state.query, "crate ");
    assert_eq!(state.selected_idx, 0);
    assert!(!state.vim_normal);
    assert_eq!(state.toast, "Context Tool -> Crates");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "crate");

    // Unknown mode ID is a strict no-op (preserves query, selection, toast, and active pill)
    state.move_down();
    assert_eq!(state.selected_idx, 1);
    state.select_mode("unknown-mode".to_string());
    assert_eq!(state.trigger_key, "crate");
    assert_eq!(state.query, "crate ");
    assert_eq!(state.selected_idx, 1);
    assert_eq!(state.toast, "Context Tool -> Crates");
    assert_flat_ring(&state, &["files", "rg", "crate", "zip"], "crate");

    // Browser context ring transitions cleanly onto the 4-tab browser tool ring
    state.set_context("browser".to_string());
    assert_flat_ring(&state, &["ctx", "otp", "clip", "qr"], "ctx");
    state.select_mode("otp".to_string());
    assert_eq!(state.trigger_key, "otp");
    assert_eq!(state.query, "otp ");
    assert_flat_ring(&state, &["otp", "clip", "qr", "tab"], "otp");

    // Query-parsed sub-mode ring (`gpt`) where `trigger_key` stays `"gpt"` across all 4 tabs
    state.set_query("gpt ".to_string());
    assert_flat_ring(
        &state,
        &["ai-overview", "ai-sum", "ai-fix", "ai-ollama"],
        "ai-overview",
    );
    state.cycle_mode_next();
    assert_eq!(state.query, "gpt summarize");
    assert_flat_ring(
        &state,
        &["ai-overview", "ai-sum", "ai-fix", "ai-ollama"],
        "ai-sum",
    );
    state.cycle_mode_next();
    assert_eq!(state.query, "gpt fix");
    assert_flat_ring(
        &state,
        &["ai-overview", "ai-sum", "ai-fix", "ai-ollama"],
        "ai-fix",
    );
    state.cycle_mode_next();
    assert_eq!(state.query, "gpt @ollama summarize");
    assert_flat_ring(
        &state,
        &["ai-overview", "ai-sum", "ai-fix", "ai-ollama"],
        "ai-ollama",
    );
    state.cycle_mode_next();
    assert_eq!(state.query, "gpt ");
    assert_flat_ring(
        &state,
        &["ai-overview", "ai-sum", "ai-fix", "ai-ollama"],
        "ai-overview",
    );

    // Single-tool query without a switcher ring hides mode pills and ignores next/prev/select
    state.set_query("= 128 * 4".to_string());
    assert!(!state.has_mode_pills);
    assert!(state.mode_pills.is_empty());
    assert_eq!(state.mode_count_label, "");
    state.cycle_mode_next();
    state.cycle_mode_prev();
    state.select_mode("files".to_string());
    assert_eq!(state.query, "= 128 * 4");
    assert!(!state.has_mode_pills);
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
