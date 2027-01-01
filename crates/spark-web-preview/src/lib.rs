pub mod engine;
#[rustfmt::skip]
pub mod generated;
pub mod pinyin;
pub mod virtual_fs;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn wasm_main() {
    generated::App::run();
}

#[cfg(test)]
mod tests {
    use crate::engine::{DEMO_JWT, PreviewEngine};
    use crate::generated::page_home;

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
    }

    #[test]
    fn pinyin_virtual_files_and_context_switching_work() {
        let mut engine = PreviewEngine::new();
        let (_, py_items) = engine.search("wx");
        assert!(py_items.iter().any(|i| i.title.contains("WeChat")));

        let (_, dir_items) = engine.search("~/projects/spark/");
        assert!(dir_items.iter().any(|i| i.title == "Cargo.toml"));
        assert!(dir_items.iter().any(|i| i.title == "release-v0.1.1.zip"));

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
    fn state_actions_drive_controls_vim_and_plugin_toggles() {
        let mut state = page_home::State::default();
        assert!(!state.items.is_empty());

        state.run_preset("sys ".to_string());
        assert_eq!(state.trigger_key, "sys");
        assert!(state.items.iter().any(|i| i.control_key == "dark_mode"));

        let before_dark = state.dark_mode;
        state.toggle_control("dark_mode".to_string());
        assert_ne!(state.dark_mode, before_dark);

        state.enter_normal();
        assert!(state.vim_normal);
        state.leap_row("1".to_string());
        assert_eq!(state.selected_idx, 0);
        state.enter_insert();
        assert!(!state.vim_normal);

        state.toggle_plugin("calc".to_string());
        state.set_query("2^16".to_string());
        assert!(!state.items.iter().any(|i| i.badge == "Calculator"));
    }
}
