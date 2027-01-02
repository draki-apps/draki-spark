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
    pub(super) preset_query: String,
}

impl PreviewEngine {
    pub(super) fn catalog_items(&self) -> Vec<CatalogEntry> {
        let mut items = vec![
            CatalogEntry {
                id: "app:vscode".to_string(),
                title: "Visual Studio Code".to_string(),
                han_alias: "代码编辑器".to_string(),
                subtitle: "Application · Matched by fuzzy or Pinyin (`dmbjq` / `daima`)"
                    .to_string(),
                badge: "App".to_string(),
                icon_key: "code".to_string(),
                preview_body: "Visual Studio Code\n\nRecent workspaces:\n  ~/projects/spark\n  ~/projects/draki\n\nRanked in 0ms via in-memory SQLite WAL frecency + 2-launch latches.".to_string(),
                path: String::new(),
                preset_query: String::new(),
            },
            CatalogEntry {
                id: "app:ghostty".to_string(),
                title: "Ghostty Terminal (zd / zhongduan)".to_string(),
                han_alias: "终端".to_string(),
                subtitle: "Application · GPU-accelerated terminal (`zd` / `zhongduan`)"
                    .to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "terminal".to_string(),
                preview_body: "Ghostty Terminal\n\nContext Provider reads live working directory via proc_pidinfo (macOS), child-shell PEB (Windows), and /proc/<pid>/cwd + tmux (Linux).".to_string(),
                path: String::new(),
                preset_query: String::new(),
            },
            CatalogEntry {
                id: "app:wechat".to_string(),
                title: "WeChat (wx / weixin)".to_string(),
                han_alias: "微信".to_string(),
                subtitle: "Application · Matched via embedded 20,992-char pinyin.bin".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "sparkle".to_string(),
                preview_body: "WeChat (微信)\n\nDemonstrates Spark's embedded 20,992-character toneless Mandarin Pinyin index (`wx` or `weixin`) compiled straight into WebAssembly with 0ms lookup.".to_string(),
                path: String::new(),
                preset_query: String::new(),
            },
            CatalogEntry {
                id: "app:notes".to_string(),
                title: "Quick Notes Scratchpad (bj / biji)".to_string(),
                han_alias: "快速笔记备忘录".to_string(),
                subtitle: "Press Enter to open `note ` · Conflict-safe WebDAV Markdown".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "note".to_string(),
                preview_body: "Quick Notes (`note` / `notes` / `memo`)\n\nCapture `#tag` Markdown notes locally and sync across macOS, Windows, and Linux via OS Keychain + HTTPS WebDAV.".to_string(),
                path: String::new(),
                preset_query: "note ".to_string(),
            },
            CatalogEntry {
                id: "app:browser".to_string(),
                title: "Arc Browser (llq / liulanqi)".to_string(),
                han_alias: "浏览器".to_string(),
                subtitle: "Application · Live tabs via AppleScript, CDP & Firefox mozLz40"
                    .to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "browser".to_string(),
                preview_body: "Arc Browser (浏览器)\n\nMatched via Pinyin (`llq` / `liulanqi`). Pairs with `tab `, `bm `, `hist `, `clip `, and `otp `.".to_string(),
                path: String::new(),
                preset_query: String::new(),
            },
            CatalogEntry {
                id: "app:calculator".to_string(),
                title: "Calculator (jsq / jisuanqi)".to_string(),
                han_alias: "计算器".to_string(),
                subtitle: "Try typing `= 128 * 4`, `100 km to mi`, or `2^16` directly".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "calculator".to_string(),
                preview_body: "Numbat Scientific Calculator\n\nEvaluate math, physics units, binary sizes, and trigonometry inline (`= 128 * 4` -> `512`).".to_string(),
                path: String::new(),
                preset_query: "= 128 * 4".to_string(),
            },
            CatalogEntry {
                id: "app:settings".to_string(),
                title: "Spark Settings (sz / shezhi)".to_string(),
                han_alias: "设置".to_string(),
                subtitle: "Configure theme, Vim mode & toggle 37 WASM plugins ON/OFF".to_string(),
                badge: "Pinyin".to_string(),
                icon_key: "gear".to_string(),
                preview_body: "Spark Settings\n\nClick Settings in the toolbar (or Cmd+, / Ctrl+,) to toggle individual plugins, switch Light/Dark themes, and inspect shortcuts.".to_string(),
                path: String::new(),
                preset_query: String::new(),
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
                preset_query: String::new(),
            });
        }
        items
    }
}
