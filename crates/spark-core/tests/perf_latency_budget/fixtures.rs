//! Hermetic deterministic fixtures for Spark keystroke-latency & allocation-budget gates.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use spark_core::apps::AppEntry;
use spark_core::engine::FrecencyStore;
use spark_core::notes::NotesStore;
use spark_core::{
    AsyncPluginProvider, PluginActionOutcome, PluginTriggerMeta, QueryContext, QueryHistoryConfig,
    QueryHistoryStore, SearchItem, SparkEngine,
};
use tokio_util::sync::CancellationToken;

pub const FIXED_NOW_MS: i64 = 1_798_900_000_000;

/// Static plugin catalog exposing realistic launcher triggers while keeping Tier-1 pure.
pub struct StaticTriggerCatalog {
    triggers: Arc<Vec<PluginTriggerMeta>>,
}

impl StaticTriggerCatalog {
    pub fn realistic() -> Self {
        let trig = |id: &str, name: &str, kw: &str, icon: &str| PluginTriggerMeta {
            plugin_id: id.to_owned(),
            name: name.to_owned(),
            trigger: kw.to_owned(),
            icon_key: icon.to_owned(),
            accent_hex: "#0A84FF".to_owned(),
            placeholder: format!("Search {name}"),
            debounce_ms: 0,
        };
        Self {
            triggers: Arc::new(vec![
                trig("quicklinks", "Quicklinks", "ql", "globe"),
                trig("snippets", "Snippets", "snip", "snippet"),
                trig("marks", "Marks", "mk", "bookmark"),
                trig("notes", "Quick Notes", "nt", "note"),
                trig("ripgrep-pro", "Ripgrep Workspace", "rgp", "search"),
                trig("ai", "Quick AI", "gpt", "sparkles"),
            ]),
        }
    }
}

impl AsyncPluginProvider for StaticTriggerCatalog {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        (*self.triggers).clone()
    }

    fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        Arc::clone(&self.triggers)
    }

    fn query<'a>(
        &'a self,
        _ctx: QueryContext,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        Box::pin(async { Vec::new() })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        _payload: &'a str,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let msg = format!("unsupported test action {plugin_id}:{action_id}");
        Box::pin(async move { Err(anyhow::anyhow!(msg)) })
    }
}

/// Builds 200 synthetic realistic apps spanning English, CJK, polyphonic Han, and camelCase names.
pub fn build_synthetic_apps_200() -> Vec<AppEntry> {
    let curated: &[(&str, &str, &[&str], bool)] = &[
        ("Safari", "Safari.app", &["browser", "web"], false),
        ("Visual Studio Code", "VSCode.app", &["code", "ide"], false),
        ("微信", "WeChat.app", &["wechat", "im"], false),
        ("微信开发者工具", "WeChatDevTools.app", &["wxdt"], false),
        ("飞书云文档", "FeishuDocs.app", &["lark", "docs"], false),
        ("企业微信", "WeCom.app", &["wecom", "work"], false),
        ("网易云音乐", "NetEaseMusic.app", &["music"], false),
        ("重庆银行企业端", "CQBankPro.app", &["bank"], false),
        ("行长审批工作台", "BankApproval.app", &["approval"], false),
        ("成长计划看板", "GrowthBoard.app", &["roadmap"], false),
        (
            "Ripgrep Code Search",
            "RipgrepGui.app",
            &["rg", "fn"],
            false,
        ),
        ("Terminal", "Terminal.app", &["shell", "zsh"], false),
        ("Activity Monitor", "ActivityMonitor.app", &["rss"], false),
        ("Network Settings", "Network.prefPane", &["wifi"], true),
    ];
    let cjk_rot = [
        ("终端管理器", "terminal"),
        ("系统监控中心", "monitor"),
        ("云端笔记助手", "notes"),
        ("代码审查工作台", "review"),
        ("项目里程碑日历", "calendar"),
        ("数据库调试工具", "sqlite"),
    ];
    let families = [
        "Studio",
        "Console",
        "Inspector",
        "Navigator",
        "Workbench",
        "Profiler",
    ];
    let domains = [
        "Rust",
        "Kubernetes",
        "GraphQL",
        "Vector",
        "Shader",
        "Audio",
        "Packet",
        "Schema",
    ];

    let mut out = Vec::with_capacity(200);
    for &(name, leaf, kw, is_setting) in curated {
        out.push(AppEntry {
            name: name.to_owned(),
            path: format!("/opt/spark-perf/apps/{leaf}"),
            bundle_id: Some(format!("dev.draki.perf.{}", out.len())),
            is_setting,
            keywords: kw.iter().map(|s| (*s).to_owned()).collect(),
        });
    }
    while out.len() < 200 {
        let idx = out.len();
        let (name, kw) = if idx.is_multiple_of(5) {
            let (cjk_base, tag) = cjk_rot[(idx / 5) % cjk_rot.len()];
            (
                format!("{cjk_base} {idx:03}"),
                vec![tag.to_owned(), format!("app{idx:03}")],
            )
        } else {
            (
                format!(
                    "{}{} {idx:03}",
                    domains[idx % domains.len()],
                    families[idx % families.len()]
                ),
                vec![format!("app{idx:03}"), format!("tool_{idx:03}")],
            )
        };
        out.push(AppEntry {
            name,
            path: format!("/opt/spark-perf/apps/Synthetic_{idx:03}.app"),
            bundle_id: Some(format!("dev.draki.perf.app{idx:03}")),
            is_setting: idx.is_multiple_of(20),
            keywords: kw,
        });
    }
    assert_eq!(out.len(), 200);
    out
}

/// Builds 50 deterministic calculator expressions with expected output substrings.
pub fn build_calculator_expressions_50() -> Vec<(String, String)> {
    let mut exprs: Vec<(String, String)> = [
        ("128*42+19", "5395"),
        ("=128*42+19", "5395"),
        ("128×42＋19", "5395"),
        ("(1024 * 64) + 512", "66048"),
        ("2^16 - 1", "65535"),
        ("sqrt(144) + 29", "41"),
        ("4096 / 16 + 7", "263"),
        ("(250 + 750) * 3 / 4", "750"),
        ("3600 / 60 / 60", "1"),
        ("=99 * 101", "9999"),
    ]
    .into_iter()
    .map(|(e, r)| (e.to_owned(), r.to_owned()))
    .collect();
    for k in 0..40_usize {
        let (a, b, c) = ((k + 12) * 7, (k % 9) + 3, (k * 5) + 11);
        let expr = match k % 3 {
            0 => format!("=({a} * {b}) + {c}"),
            1 => format!("{a} * {b} + {c}"),
            _ => format!("({a}*{b})+{c}"),
        };
        exprs.push((expr, (a * b + c).to_string()));
    }
    assert_eq!(exprs.len(), 50);
    exprs
}

/// Seeds 200 distinct `(query_norm, item_id)` frecency rows including 2-launch latches.
pub fn seed_frecency_200(apps: &[AppEntry]) -> FrecencyStore {
    let store = FrecencyStore::in_memory();
    for (idx, entry) in apps.iter().enumerate() {
        let prefix = if entry.is_setting { "setting" } else { "app" };
        let item_id = format!("{prefix}:{}", entry.path);
        let query = match idx {
            0 => "saf".to_owned(),
            1 => "vsc".to_owned(),
            2 => "wx".to_owned(),
            4 => "fs".to_owned(),
            10 => "rg".to_owned(),
            _ => format!("q_frec_{idx:03}"),
        };
        let ts = FIXED_NOW_MS - (idx as i64) * 60_000;
        store.record_at(&query, &item_id, ts);
        if idx < 15 {
            store.record_at(&query, &item_id, ts + 1_000);
        }
    }
    assert_eq!(store.usage_counts_at(FIXED_NOW_MS).len(), 200);
    store
}

/// Seeds `count` unique query history rows covering English, CJK, emoji, math, and mixed case.
pub fn seed_query_history(count: usize) -> QueryHistoryStore {
    let store = QueryHistoryStore::in_memory_with_config(QueryHistoryConfig {
        max_entries: count.max(1_000),
        enabled: true,
    });
    let templates = [
        "safari reading list sync",
        "微信开发者工具 skyline 渲染",
        "飞书云文档 2027 季度规划",
        "rg fn search_instant_local",
        "128*42+19",
        "🚀👨‍👩‍👧‍👦 deploy spark release v0.3",
        "🧪🔬 cargo test perf_latency_budget",
        "SaFaRi WebInspector Profiler",
        "f quarterly_architecture_review",
        "gg rust nucleo fuzzy matcher",
    ];
    for idx in 0..count {
        let base = templates[idx % templates.len()];
        let query = if idx < templates.len() {
            base.to_owned()
        } else {
            format!("{base} #{idx:04}")
        };
        let ts = FIXED_NOW_MS - ((count - idx) as i64) * 1_000;
        assert!(store.record_at(&query, None, ts).is_some());
        if idx.is_multiple_of(20) {
            store.record_at(&query, None, ts + 500);
        }
    }
    assert_eq!(store.len(), count);
    store
}

/// Creates `count` Markdown notes on disk with tags, checklists, CJK, CamelCase, and pins.
pub fn seed_markdown_notes(config_dir: &Path, count: usize) -> NotesStore {
    let store = NotesStore::new(config_dir);
    let cjk_titles = [
        "微信端到端延迟预算",
        "飞书云文档同步架构",
        "重庆节点压测报告",
        "系统监控内存基线",
        "终端快捷键检索规范",
    ];
    for idx in 0..count {
        let (title, tags) = if idx.is_multiple_of(4) {
            (
                format!("{} {idx:03}", cjk_titles[(idx / 4) % cjk_titles.len()]),
                "#perf #cjk #work/q1",
            )
        } else if idx.is_multiple_of(3) {
            (
                format!("SparkLatencyGate{idx:03}"),
                "#perf #rust #arch/latency",
            )
        } else {
            (
                format!("Architecture Roadmap Note {idx:03}"),
                "#roadmap #work/q1",
            )
        };
        let body = format!(
            "{tags}\n\n- [x] Verify p99 budget {idx}\n- [ ] Audit allocations\n\nNote #{idx:03}.\n"
        );
        let doc = store
            .create_note(Some(&title), &body)
            .expect("create markdown note");
        if idx < 4 {
            assert!(store.toggle_pin(&doc.id).expect("pin top synthetic note"));
        }
    }
    assert_eq!(store.note_counts(), (count, 0));
    store
}

/// Populates isolated fixture directories and warms Tier-1 & pinyin file caches.
pub async fn seed_and_warm_files(root_dir: &Path, engine: &SparkEngine) {
    let (docs, desk, down) = (
        root_dir.join("Documents"),
        root_dir.join("Desktop"),
        root_dir.join("Downloads"),
    );
    for dir in [&docs, &desk, &down] {
        std::fs::create_dir_all(dir).expect("create fixture subdir");
    }
    for (path, body) in [
        (docs.join("safari_latency_profile.md"), "# Safari\n"),
        (docs.join("微信架构设计_2027.md"), "# 微信架构\n"),
        (docs.join("飞书季度规划_2027.pdf"), "PDF\n"),
        (desk.join("重庆财务报表_2027.xlsx"), "XLSX\n"),
        (desk.join("rg_fn_router_bench.rs"), "pub fn rg_fn() {}\n"),
        (down.join("项目里程碑_路线图.md"), "# 里程碑\n"),
    ] {
        std::fs::write(path, body).expect("write fixture file");
    }
    for idx in 0..24_usize {
        std::fs::write(
            docs.join(format!("spark_module_{idx:02}.rs")),
            format!("pub const M_{idx}: usize = {idx};\n"),
        )
        .expect("write module file");
    }
    for q in [
        "sa", "saf", "safa", "safar", "safari", "微信", "rg", "rg f", "rg fn", "f safari",
        "f rg_fn", "f 微信", "wxjg", "fsjd", "cqcw", "xmlcb",
    ] {
        let _ = engine.search(q, 20).await;
    }
}

/// Deterministic 100-keystroke sequence covering incremental typing, CJK, math, `rg fn`, and `""`.
pub fn build_100_sequential_keystrokes() -> Vec<&'static str> {
    let base: &[&str] = &[
        "s",
        "sa",
        "saf",
        "safa",
        "safar",
        "safari",
        "safar",
        "safa",
        "saf",
        "sa",
        "s",
        "",
        "微",
        "微信",
        "微",
        "",
        "w",
        "wx",
        "wei",
        "weixin",
        "1",
        "12",
        "128",
        "128*",
        "128*4",
        "128*42",
        "128*42+",
        "128*42+1",
        "128*42+19",
        "=128*42+19",
        "=256*16",
        "",
        "r",
        "rg",
        "rg ",
        "rg f",
        "rg fn",
        "rg f",
        "rg",
        "r",
        "",
        "rg fn",
        "f safari",
        "f rg_fn",
        "f 微信",
        "gg rust",
        "cqyh",
        "xzsp",
        "vsc",
        "",
    ];
    assert_eq!(base.len(), 50);
    let mut seq = Vec::with_capacity(100);
    seq.extend_from_slice(base);
    seq.extend_from_slice(base);
    seq
}
