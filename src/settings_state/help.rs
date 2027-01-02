use super::super::*;

struct HelpMeta {
    id: &'static str,
    title_en: &'static str,
    title_zh: &'static str,
    trigger: &'static str,
}

const fn entry(
    id: &'static str,
    title_en: &'static str,
    title_zh: &'static str,
    trigger: &'static str,
) -> HelpMeta {
    HelpMeta {
        id,
        title_en,
        title_zh,
        trigger,
    }
}

const HELP_INDEX: &[HelpMeta] = &[
    entry(
        "marks",
        "Global Single-Letter Marks",
        "全局单字母标记",
        "mk / '",
    ),
    entry(
        "hotkeys",
        "Hotkeys & Vim / Leap Mode",
        "快捷键与 Vim / Leap 模式",
        "Alt+Space",
    ),
    entry("sync", "WebDAV Config Sync", "WebDAV 配置同步", "Sync"),
    entry(
        "permissions",
        "Permissions & Sandbox",
        "权限与沙箱",
        "macOS TCC",
    ),
    entry("web-search", "Web Search", "网页搜索", "gg / ddg"),
    entry("calculator", "Calculator & Units", "计算器与单位换算", "="),
    entry("clipboard", "Clipboard History", "剪贴板历史", "cb"),
    entry(
        "files",
        "File Search, Browsing & Buffer",
        "文件搜索、目录浏览与缓冲区",
        "f / ~ / buf",
    ),
    entry("ai", "AI Chat & Models", "AI 对话与模型", "gpt"),
    entry(
        "archive-compress",
        "Archive & Compress",
        "归档与压缩",
        "zip",
    ),
    entry("bitwarden", "Bitwarden", "Bitwarden 密码库", "bw"),
    entry("bookmarks", "Bookmarks", "浏览器书签", "bm"),
    entry("browser-history", "Browser History", "浏览器历史", "hist"),
    entry("browser-tabs", "Browser Tabs", "浏览器标签页", "tab"),
    entry("case-converter", "Case Converter", "命名格式转换", "case"),
    entry("color-picker", "Color Picker", "取色器与颜色转换", "color"),
    entry("devtools", "Devtools", "开发者工具集", "dev"),
    entry("docker-manager", "Docker", "Docker 容器管理", "dk"),
    entry("editor-projects", "Editor Projects", "编辑器项目", "proj"),
    entry("emoji", "Emoji", "Emoji 表情", "em"),
    entry("github", "GitHub", "GitHub 搜索", "gh"),
    entry("hash-tools", "Hash & Base64", "哈希校验与 Base64", "hash"),
    entry("image-tools", "Image Tools", "图片工具", "img"),
    entry("jwt-cert", "JWT & Certificates", "JWT 与证书解析", "jwt"),
    entry("k8s-manager", "Kubernetes", "Kubernetes 管理", "k8s"),
    entry("kill-process", "Kill Process", "结束进程", "kill"),
    entry("live-grep", "Live Grep", "实时全文检索", "rg"),
    entry("menu-bar", "Menu Bar Search", "菜单栏搜索", "menu"),
    entry("ocr-qr", "OCR & QR", "OCR 识字与扫码", "ocr"),
    entry("os-system", "System", "macOS 系统控制", "sys"),
    entry("pdf-tools", "PDF Tools", "PDF 工具", "pdf"),
    entry(
        "pkg-registry",
        "Package Registry",
        "包仓库与依赖审计",
        "crate",
    ),
    entry("port-killer", "Port Killer", "端口查杀", "port"),
    entry("process-manager", "Process Manager", "进程监控", "top"),
    entry("qr-code", "QR Code", "二维码生成", "qr"),
    entry("quicklinks", "Quicklinks", "快速链接", "ql"),
    entry("snippets", "Snippets", "文本片段", "snip"),
    entry("ssh-connect", "SSH Connect", "SSH 连接", "ssh"),
    entry("tailscale", "Tailscale", "Tailscale 节点", "ts"),
    entry("tmux", "tmux", "tmux 窗格与上下文", "tmux"),
    entry("totp-vault", "TOTP Vault", "TOTP 加密保险库", "otp"),
    entry("translate", "Translate", "翻译与词典", "tr"),
    entry("web-clipper", "Web Clipper", "网页剪藏与链接净化", "clip"),
    entry("window-manager", "Window Management", "窗口管理", "wm"),
    entry("window-switcher", "Window Switcher", "窗口切换", "win"),
];

pub(crate) fn lookup_help_meta(topic: &str) -> Option<(&'static str, &'static str, &'static str)> {
    HELP_INDEX
        .iter()
        .find(|entry| entry.id == topic)
        .map(|entry| (entry.title_en, entry.title_zh, entry.trigger))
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
            self.help_topic = target;
            self.help_title_en = "Help & Guides".to_string();
            self.help_title_zh = "帮助文档".to_string();
            self.help_trigger.clear();
            self.help_found = true;
            crate::runtime_bridge::save_help_titles("Help & Guides", "帮助文档");
            return;
        }
        if let Some((title_en, title_zh, trigger)) = lookup_help_meta(&target) {
            self.help_topic = target.clone();
            self.help_title_en = title_en.to_string();
            self.help_title_zh = title_zh.to_string();
            self.help_trigger = trigger.to_string();
            self.help_found = true;
            crate::runtime_bridge::save_help_titles(title_en, title_zh);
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
