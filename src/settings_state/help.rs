use super::super::*;

struct HelpMeta {
    id: &'static str,
    trigger: &'static str,
}

const fn entry(id: &'static str, trigger: &'static str) -> HelpMeta {
    HelpMeta { id, trigger }
}

const HELP_INDEX: &[HelpMeta] = &[
    entry("marks", "mk / '"),
    entry("hotkeys", "Alt+Space"),
    entry("sync", "Sync"),
    entry("permissions", "macOS TCC"),
    entry("web-search", "gg / ddg"),
    entry("calculator", "="),
    entry("clipboard", "cb"),
    entry("files", "f / ~ / buf"),
    entry("ai", "gpt"),
    entry("archive-compress", "zip"),
    entry("bitwarden", "bw"),
    entry("bookmarks", "bm"),
    entry("browser-history", "hist"),
    entry("browser-tabs", "tab"),
    entry("case-converter", "case"),
    entry("color-picker", "color"),
    entry("devtools", "dev"),
    entry("docker-manager", "dk"),
    entry("editor-projects", "proj"),
    entry("emoji", "em"),
    entry("github", "gh"),
    entry("hash-tools", "hash"),
    entry("image-tools", "img"),
    entry("jwt-cert", "jwt"),
    entry("k8s-manager", "k8s"),
    entry("kill-process", "kill"),
    entry("live-grep", "rg"),
    entry("menu-bar", "menu"),
    entry("ocr-qr", "ocr"),
    entry("os-system", "sys"),
    entry("pdf-tools", "pdf"),
    entry("pkg-registry", "crate"),
    entry("port-killer", "port"),
    entry("process-manager", "top"),
    entry("qr-code", "qr"),
    entry("quicklinks", "ql"),
    entry("snippets", "snip"),
    entry("ssh-connect", "ssh"),
    entry("tailscale", "ts"),
    entry("tmux", "tmux"),
    entry("totp-vault", "otp"),
    entry("translate", "tr"),
    entry("web-clipper", "clip"),
    entry("window-manager", "wm"),
    entry("window-switcher", "win"),
];

pub(crate) fn lookup_help_meta(topic: &str) -> Option<(String, String, &'static str)> {
    let meta = HELP_INDEX.iter().find(|entry| entry.id == topic)?;
    let key = format!("help.titles.{}", meta.id);
    let title_en = spark_core::i18n::t_for(spark_core::i18n::DEFAULT_LOCALE, &key);
    let title_zh = spark_core::i18n::t_for(spark_core::i18n::ZH_CN_LOCALE, &key);
    Some((title_en, title_zh, meta.trigger))
}

pub(crate) fn help_route_for(topic: &str) -> Option<String> {
    let meta = HELP_INDEX.iter().find(|entry| entry.id == topic)?;
    Some(format!("/settings/help?{}=1", meta.id))
}

#[cfg(test)]
pub(crate) fn all_help_ids() -> Vec<&'static str> {
    HELP_INDEX.iter().map(|entry| entry.id).collect()
}

impl State {
    pub(crate) fn do_select_tab(&mut self, tab: String) {
        let normalized = tab.trim();
        if !normalized.is_empty() {
            self.active_tab = normalized.to_string();
            crate::runtime_bridge::save_settings_tab(normalized);
        }
        self.do_close_help();
    }

    pub(crate) fn do_open_help(&mut self, topic: String) {
        let trimmed = topic.trim().to_ascii_lowercase();
        let target = if trimmed.is_empty() {
            "index".to_string()
        } else {
            trimmed
        };
        if target == "index" {
            let title_en =
                spark_core::i18n::t_for(spark_core::i18n::DEFAULT_LOCALE, "help.indexTitle");
            let title_zh =
                spark_core::i18n::t_for(spark_core::i18n::ZH_CN_LOCALE, "help.indexTitle");
            self.help_topic = target;
            crate::runtime_bridge::save_help_titles(&title_en, &title_zh);
            self.help_title_en = title_en;
            self.help_title_zh = title_zh;
            self.help_trigger.clear();
            self.help_found = true;
            return;
        }
        if let Some((title_en, title_zh, trigger)) = lookup_help_meta(&target) {
            self.help_topic = target.clone();
            crate::runtime_bridge::save_help_titles(&title_en, &title_zh);
            self.help_title_en = title_en;
            self.help_title_zh = title_zh;
            self.help_trigger = trigger.to_string();
            self.help_found = true;
            if let Some(route) = help_route_for(&target) {
                crate::runtime_bridge::navigate_settings(&route);
            }
        } else {
            self.help_topic = target.clone();
            self.help_title_en = target.clone();
            self.help_title_zh = target;
            self.help_trigger.clear();
            self.help_found = false;
        }
    }

    pub(crate) fn do_close_help(&mut self) {
        self.help_topic.clear();
        self.help_title_en.clear();
        self.help_title_zh.clear();
        self.help_trigger.clear();
        self.help_found = false;
    }

    pub(crate) fn do_handle_escape(&mut self) {
        if !self.help_topic.is_empty() {
            self.do_close_help();
        } else {
            self.do_close_settings();
        }
    }
}
