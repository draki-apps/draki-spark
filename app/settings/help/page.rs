use draki_contract::{draki_actions, draki_model};

#[draki_model]
#[derive(Debug)]
pub struct State {
    pub effective_locale: String,
    pub plugin_count: usize,
    pub snippet_count: usize,
    pub quicklink_count: usize,
    pub mark_count: usize,
    pub help_title_en: String,
    pub help_title_zh: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            effective_locale: "en".to_string(),
            plugin_count: 0,
            snippet_count: 0,
            quicklink_count: 0,
            mark_count: 0,
            help_title_en: spark_core::i18n::t_for(
                spark_core::i18n::DEFAULT_LOCALE,
                "help.indexTitle",
            ),
            help_title_zh: spark_core::i18n::t_for(
                spark_core::i18n::ZH_CN_LOCALE,
                "help.indexTitle",
            ),
        }
    }
}

#[draki_actions]
impl State {
    #[draki(on_mount)]
    pub fn load_help(&mut self) {
        self.effective_locale = crate::runtime_bridge::effective_locale();
        let (plugins, snippets, quicklinks, marks) =
            crate::runtime_bridge::settings_sidebar_counts();
        self.plugin_count = plugins;
        self.snippet_count = snippets;
        self.quicklink_count = quicklinks;
        self.mark_count = marks;
        let (title_en, title_zh) = crate::runtime_bridge::current_help_titles();
        self.help_title_en = title_en;
        self.help_title_zh = title_zh;
        crate::runtime_bridge::apply_saved_theme();
    }

    #[draki(on_plugin_event = "spark-host:locale-changed")]
    pub fn on_locale_changed(&mut self, payload: String) {
        let trimmed = payload.trim();
        if trimmed == "en" || trimmed == "zh-CN" {
            self.effective_locale = trimmed.to_string();
        } else {
            self.effective_locale = crate::runtime_bridge::effective_locale();
        }
    }

    pub fn go_back(&mut self) {
        crate::runtime_bridge::set_return_to_help_index(false);
        crate::runtime_bridge::navigate_settings("/settings");
    }

    pub fn open_index(&mut self) {
        crate::runtime_bridge::set_return_to_help_index(true);
        crate::runtime_bridge::navigate_settings("/settings");
    }

    pub fn open_tab(&mut self, tab: String) {
        crate::runtime_bridge::save_settings_tab(&tab);
        crate::runtime_bridge::set_return_to_help_index(false);
        crate::runtime_bridge::navigate_settings("/settings");
    }

    pub fn close_settings(&mut self) {
        crate::runtime_bridge::close_settings();
    }
}
