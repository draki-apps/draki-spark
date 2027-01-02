pub mod engine;
#[rustfmt::skip]
pub mod generated;
pub mod pinyin;
pub mod virtual_fs;

// Link transitive wasm32 RNG backends (`getrandom` 0.2 `js` and 0.3 `wasm_js`) cleanly.
#[cfg(target_arch = "wasm32")]
use {getrandom as _, getrandom_02 as _};

#[cfg(target_arch = "wasm32")]
mod web_host {
    use std::sync::{Arc, Mutex, OnceLock};

    use draki_runtime::{
        AppCommand, AppHandle, AppLifecycle, EngineKind, PluginEvent, ThemeMessage, WindowCommand,
    };

    use crate::generated::{self, App, AppMessage, page_home_combined, page_home_msg};

    const WEB_HOST_PLUGIN: &str = "spark-web-host";
    static WEB_APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();

    pub(super) fn send_event(kind: &str, payload: &str) {
        if let Some(handle) = WEB_APP_HANDLE.get() {
            let _ = handle.send(AppCommand::Plugin(PluginEvent {
                plugin: WEB_HOST_PLUGIN.to_string(),
                kind: kind.to_string(),
                payload: payload.to_string(),
            }));
        }
    }

    fn focus_query(app: &mut App, window: &mut gpui::Window, cx: &mut gpui::Context<App>) {
        app.handle_host_command(
            AppCommand::Window(WindowCommand::FocusInput {
                id: "preview-query".to_string(),
            }),
            window,
            cx,
        );
    }

    fn handle_command(
        app: &mut App,
        cmd: AppCommand,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<App>,
    ) {
        if let AppCommand::Plugin(ref ev) = cmd
            && ev.plugin == WEB_HOST_PLUGIN
        {
            match ev.kind.as_str() {
                "set-context" => {
                    let msg = AppMessage::PageHome(page_home_combined::Message::Data(
                        page_home_msg::Message::SetContext(ev.payload.clone()),
                    ));
                    app.dispatch(msg, window, cx);
                    focus_query(app, window, cx);
                    return;
                }
                "reset-preview" => {
                    let msg = AppMessage::Batch(vec![
                        AppMessage::PageHome(page_home_combined::Message::Data(
                            page_home_msg::Message::ResetPreview,
                        )),
                        AppMessage::Theme(ThemeMessage::SetDark),
                    ]);
                    app.dispatch(msg, window, cx);
                    focus_query(app, window, cx);
                    return;
                }
                _ => {}
            }
        }
        app.handle_host_command(cmd, window, cx);
    }

    pub(super) fn run() {
        let config = App::builder().build_window_config();
        let lifecycle = Arc::new(Mutex::new(AppLifecycle::new(
            "Spark Web Preview",
            "dev.draki.spark.web-preview",
            EngineKind::Gpui,
        )));
        {
            let guard = lifecycle
                .lock()
                .expect("web preview lifecycle mutex poisoned");
            let _ = WEB_APP_HANDLE.set(guard.handle());
        }
        draki_gpui_core::run_multi_window_app(
            config,
            lifecycle,
            |_open_ctx, window, cx| generated::App::new(window, cx),
            handle_command,
        );
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn wasm_main() {
    web_host::run();
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn spark_set_context(context_id: &str) {
    web_host::send_event("set-context", context_id);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn spark_reset_preview() {
    web_host::send_event("reset-preview", "");
}

#[cfg(test)]
mod history_notes_tests;
#[cfg(test)]
mod showcase_tests;

#[cfg(test)]
mod tests {
    use crate::engine::{DEMO_JWT, PreviewEngine, clean_url};
    use crate::generated::page_home;
    use crate::virtual_fs::{breadcrumbs_for, normalize_browse_query};

    #[test]
    fn numbat_calculator_evaluates_math_and_units() {
        let engine = PreviewEngine::new();
        let (_, items) = engine.search("100 km to miles");
        assert!(!items.is_empty());
        assert_eq!(items[0].badge, "Calculator");
        assert!(items[0].title.contains("62.13"));

        let (_, pow_items) = engine.search("2^16");
        assert_eq!(pow_items[0].title, "65536");
    }

    #[test]
    fn crown_hashes_and_base64_work_end_to_end() {
        let engine = PreviewEngine::new();
        let (trigger, items) = engine.search("hash spark");
        assert_eq!(trigger.as_ref().map(|t| t.key.as_str()), Some("hash"));
        assert!(
            items
                .iter()
                .any(|i| i.badge == "SHA-256" && i.title.len() == 64)
        );
        assert!(
            items
                .iter()
                .any(|i| i.badge == "MD5" && i.title.len() == 32)
        );
        assert!(
            items
                .iter()
                .any(|i| i.badge == "SM3" && i.title.len() == 64)
        );

        let (_, b64_items) = engine.search("hash b64 aGVsbG8=");
        assert_eq!(b64_items[0].title, "hello");
    }

    #[test]
    fn color_case_jwt_and_qr_engines_return_expected_outputs() {
        let engine = PreviewEngine::new();

        let (_, color_items) = engine.search("#2b8cff");
        assert_eq!(color_items[0].swatch_hex, "#2B8CFF");
        assert!(color_items.iter().any(|i| i.title.starts_with("oklch(")));

        let (_, hsl_items) = engine.search("hsl(212, 100%, 58%)");
        assert_eq!(hsl_items[0].swatch_hex, "#298DFF");

        let (_, trig_hsl) = engine.search("color hsl(0deg 100% 50%)");
        assert_eq!(trig_hsl[0].swatch_hex, "#FF0000");

        let (_, named) = engine.search("white");
        assert_eq!(named[0].swatch_hex, "#FFFFFF");

        let (_, case_items) = engine.search("case sparkWebPreview");
        assert!(case_items.iter().any(|i| i.title == "spark_web_preview"));
        assert!(case_items.iter().any(|i| i.title == "spark-web-preview"));

        let (_, jwt_items) = engine.search(DEMO_JWT);
        assert!(jwt_items[0].title.contains("user_spark_01"));
        assert!(jwt_items[0].preview_body.contains("HS256"));

        let (_, qr_items) = engine.search("qr https://draki-apps.github.io/spark/");
        assert_eq!(qr_items[0].badge, "QR");
        assert!(qr_items[0].preview_body.contains("##"));

        let (_, gh_items) = engine.search("gh gpui");
        assert_eq!(gh_items[0].icon_key, "github");
    }

    #[test]
    fn utf8_multibyte_queries_and_copy_truncation_never_panic() {
        let engine = PreviewEngine::new();
        for query in [
            "微信",
            "计算器",
            "设置 ",
            "hash 微信测试",
            "color 微",
            "color 微信",
            "case 微信spark预览",
        ] {
            let (_, items) = engine.search(query);
            assert!(!items.is_empty(), "expected non-empty items for {query}");
        }

        // Verify >48-char multi-byte UTF-8 copy payload truncates on char boundaries without panic.
        let mut state = page_home::State::default();
        let long_cjk = format!("qr {}", "微".repeat(50));
        state.set_query(long_cjk);
        state.confirm_selected();
        assert!(state.toast.starts_with("Copied: "));
        assert!(state.toast.ends_with("..."));
    }

    #[test]
    fn pinyin_virtual_files_breadcrumbs_and_context_switching_work() {
        let mut engine = PreviewEngine::new();
        let (_, py_items) = engine.search("wx");
        assert!(py_items.iter().any(|i| i.title.contains("WeChat")));

        let (_, dir_items) = engine.search("~/projects/spark/");
        assert!(dir_items.iter().any(|i| i.title == "Cargo.toml"));
        assert!(dir_items.iter().any(|i| i.title == "release-v0.3.1.zip"));

        let (_, dl_items) = engine.search("~/Downloads/");
        assert_eq!(dl_items.len(), 3);
        assert!(
            dl_items
                .iter()
                .any(|i| i.title == "spark-windows-x86_64-setup.exe")
        );

        assert_eq!(
            normalize_browse_query("/projects/spark/Cargo"),
            ("~/projects/spark".to_string(), "Cargo".to_string())
        );
        let crumbs = breadcrumbs_for("~/projects/spark/Cargo.toml");
        assert_eq!(crumbs.len(), 4);
        assert_eq!(crumbs[2].target_query, "~/projects/spark/");

        assert_eq!(
            clean_url(&engine.active_tab_url),
            "https://github.com/draki-apps/spark"
        );

        engine.context_app = "browser".to_string();
        let (_, browser_items) = engine.search("");
        assert!(
            browser_items
                .iter()
                .any(|i| i.badge.contains("Current Site"))
        );
        assert!(browser_items.iter().any(|i| i.title.contains("Clean URL")));
    }

    #[test]
    fn state_actions_drive_controls_ops_vim_settings_and_plugin_toggles() {
        let mut state = page_home::State::default();
        assert!(!state.items.is_empty());

        state.run_preset("sys ".to_string());
        assert_eq!(state.trigger_key, "sys");
        assert!(state.selected_is_dark_control);
        assert!(state.items.iter().any(|i| i.control_key == "dark_mode"));

        let before_dark = state.dark_mode;
        state.toggle_control("dark_mode".to_string());
        assert_ne!(state.dark_mode, before_dark);

        state.choose_control("volume|100%".to_string());
        assert!(state.toast.contains("100%"));

        // Stateful ops mutations: Docker toggle, K8s context, Port free, Crate update, ZIP create
        state.run_preset("dk ".to_string());
        assert!(!state.selected_is_dark_control);
        state.confirm_selected();
        assert!(state.toast.contains("Stopped container"));

        state.run_preset("k8s staging".to_string());
        state.confirm_selected();
        assert!(state.toast.contains("staging-eu-west"));

        state.run_preset("port 3000".to_string());
        assert_eq!(state.items.len(), 1);
        state.confirm_selected();
        assert!(state.items.is_empty());

        state.run_preset("crate tokio".to_string());
        state.confirm_selected();
        assert_eq!(state.items[0].badge, "Up to date");

        state.run_preset("zip ".to_string());
        state.confirm_selected();
        assert!(state.toast.contains("Cargo.toml.zip"));

        // Vim Normal mode, Leap, Footer slot, and Settings Help tab
        state.run_preset("~/projects/spark/".to_string());
        state.enter_normal();
        assert!(state.vim_normal);
        state.leap_row("2".to_string());
        assert_eq!(state.selected_idx, 1);
        state.vim_footer_letter("2".to_string());
        assert!(state.toast.starts_with("Copied: ~/projects/spark/"));
        state.enter_insert();
        assert!(!state.vim_normal);

        state.toggle_settings();
        assert!(state.show_settings);
        state.set_settings_tab("help".to_string());
        assert_eq!(state.settings_tab, "help");
        state.enter_normal();
        assert!(!state.show_settings);

        state.toggle_plugin("calc".to_string());
        state.set_query("2^16".to_string());
        assert!(!state.items.iter().any(|i| i.badge == "Calculator"));
    }

    #[test]
    fn reset_preview_restores_dirty_query_overlays_theme_and_engine_mutations() {
        let mut state = page_home::State::default();

        state.set_context("browser".to_string());
        state.run_preset("port 3000".to_string());
        state.confirm_selected();
        assert!(state.items.is_empty());

        state.toggle_plugin("calc".to_string());
        state.toggle_theme();
        state.set_settings_tab("help".to_string());
        state.create_demo_note();
        state.toggle_notes_tag("#work".to_string());

        state.set_query("gpt ".to_string());
        state.history_prev();
        state.move_down();
        state.enter_normal();

        assert_eq!(state.context_app, "browser");
        assert!(!state.query.is_empty());
        assert!(state.history_cycling);
        assert_eq!(state.selected_idx, 1);
        assert!(state.vim_normal);
        assert!(!state.dark_mode);
        assert_eq!(state.settings_tab, "help");
        assert_eq!(state.notes_total_label, "5 notes");
        assert_eq!(state.notes_active_tag, "#work");
        assert_eq!(state.webdav_status, "pending");

        state.reset_preview();

        assert_eq!(state.context_app, "finder");
        assert_eq!(state.query, "");
        assert_eq!(state.selected_idx, 0);
        assert!(state.dark_mode);
        assert!(state.vim_mode);
        assert!(!state.vim_normal);
        assert!(!state.history_cycling);
        assert!(state.history_pos_label.is_empty());
        assert_eq!(state.settings_tab, "general");
        assert_eq!(state.notes_total_label, "4 notes");
        assert!(state.notes_active_tag.is_empty());
        assert_eq!(state.webdav_status, "synced");

        state.set_query("2^16".to_string());
        assert!(state.items.iter().any(|i| i.badge == "Calculator"));
        state.run_preset("port 3000".to_string());
        assert_eq!(state.items.len(), 1);

        state.toggle_vim_mode();
        state.toggle_notes_drawer();
        assert!(!state.vim_mode && state.show_notes_drawer);
        state.reset_preview();
        assert!(
            state.vim_mode
                && !state.show_notes_drawer
                && !state.show_settings
                && !state.show_history_search
        );
    }
}
