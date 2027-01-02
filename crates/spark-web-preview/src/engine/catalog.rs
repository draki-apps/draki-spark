use super::PreviewEngine;

pub(super) struct CatalogEntry {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) han_alias: String,
    pub(super) subtitle: String,
    pub(super) badge: String,
    pub(super) icon_key: String,
    pub(super) preview_body: String,
    pub(super) path: String,
}

impl PreviewEngine {
    pub(super) fn catalog_items(&self) -> Vec<CatalogEntry> {
        let mut items = vec![
            CatalogEntry {
                id: "app:vscode".to_string(),
                title: "Visual Studio Code".to_string(),
                han_alias: "代码编辑器".to_string(),
                subtitle: "Application · /Applications/Visual Studio Code.app".to_string(),
                badge: "App".to_string(),
                icon_key: "code".to_string(),
                preview_body: "Visual Studio Code\n\nRecent workspaces:\n  ~/projects/spark\n  ~/projects/draki".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:ghostty".to_string(),
                title: "Ghostty Terminal".to_string(),
                han_alias: "终端".to_string(),
                subtitle: "Application · GPU-accelerated terminal".to_string(),
                badge: "App".to_string(),
                icon_key: "terminal".to_string(),
                preview_body: "Ghostty Terminal\n\nContext Provider reads live working directory via proc_pidinfo (macOS), child-shell PEB (Windows), and /proc/<pid>/cwd + tmux (Linux).".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:wechat".to_string(),
                title: "WeChat (wx / weixin)".to_string(),
                han_alias: "微信".to_string(),
                subtitle: "Application · Matched via embedded pinyin.bin".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "sparkle".to_string(),
                preview_body: "WeChat\n\nDemonstrates Spark's embedded 20,992-character toneless Mandarin pinyin index compiled straight into WebAssembly.".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:calculator".to_string(),
                title: "Calculator (jsq / jisuanqi)".to_string(),
                han_alias: "计算器".to_string(),
                subtitle: "Try typing `100 km to mi` or `2^16` directly".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "calculator".to_string(),
                preview_body: "Numbat Scientific Calculator\n\nEvaluate math, physics units, binary sizes, and trigonometry inline without opening an app.".to_string(),
                path: String::new(),
            },
            CatalogEntry {
                id: "app:settings".to_string(),
                title: "Spark Settings (sz / shezhi)".to_string(),
                han_alias: "设置".to_string(),
                subtitle: "Configure theme, Vim mode & toggle plugins ON/OFF".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "gear".to_string(),
                preview_body: "Spark Settings\n\nClick the Settings button in the toolbar to toggle individual plugins, switch Light/Dark themes, and inspect shortcuts.".to_string(),
                path: String::new(),
            },
        ];

        for entry in &self.entries {
            items.push(CatalogEntry {
                id: format!("cat-fs:{}", entry.path),
                title: entry.name.clone(),
                han_alias: entry.name.clone(),
                subtitle: format!("{} · {}", entry.path, entry.size_label),
                badge: if entry.is_dir {
                    "Folder".to_string()
                } else {
                    "File".to_string()
                },
                icon_key: entry.icon_key.clone(),
                preview_body: entry.preview_body.clone(),
                path: entry.path.clone(),
            });
        }
        items
    }
}
