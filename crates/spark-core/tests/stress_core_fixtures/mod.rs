//! Deterministic high-scale dataset builders for `stress_core_search`.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::{Connection, params};
use spark_core::apps::AppEntry;
use spark_core::{
    AsyncPluginProvider, ClipboardStore, ItemAction, ItemKind, MarkEntry, MarkKind, MarkStore,
    PluginActionOutcome, PluginTriggerMeta, QueryContext, QuicklinkEntry, QuicklinkStore,
    SearchItem, SnippetEntry, SnippetStore,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
pub struct StressScale {
    pub label: &'static str,
    pub apps: usize,
    pub clipboard_rows: usize,
    pub record_probe: usize,
    pub marks: usize,
    pub quicklinks: usize,
    pub snippets: usize,
    pub upsert_probe: usize,
    pub queries: usize,
    pub max_p95_ms: f64,
    pub max_p99_ms: f64,
}

impl StressScale {
    pub fn from_env() -> Self {
        let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
        let full = match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "high" | "1" => true,
            "ci" | "fast" | "0" => false,
            _ => !cfg!(debug_assertions),
        };
        if full {
            Self {
                label: "full",
                apps: 5_000,
                clipboard_rows: 10_000,
                record_probe: 1_100,
                marks: 500,
                quicklinks: 500,
                snippets: 500,
                upsert_probe: 150,
                queries: 1_000,
                max_p95_ms: 120.0,
                max_p99_ms: 250.0,
            }
        } else {
            Self {
                label: "ci",
                apps: 1_250,
                clipboard_rows: 2_500,
                record_probe: 1_040,
                marks: 500,
                quicklinks: 150,
                snippets: 150,
                upsert_probe: 30,
                queries: 250,
                max_p95_ms: 250.0,
                max_p99_ms: 450.0,
            }
        }
    }
}

pub struct CatalogProvider {
    triggers: Arc<Vec<PluginTriggerMeta>>,
    marks: Vec<SearchItem>,
    quicklinks: Vec<SearchItem>,
    snippets: Vec<SearchItem>,
}

impl CatalogProvider {
    pub fn new(
        marks: Vec<SearchItem>,
        quicklinks: Vec<SearchItem>,
        snippets: Vec<SearchItem>,
    ) -> Self {
        let meta = |id: &str, name: &str, trigger: &str, icon: &str| PluginTriggerMeta {
            plugin_id: id.to_owned(),
            name: name.to_owned(),
            trigger: trigger.to_owned(),
            icon_key: icon.to_owned(),
            accent_hex: "#0A84FF".to_owned(),
            placeholder: format!("Search {name}"),
            debounce_ms: 0,
        };
        Self {
            triggers: Arc::new(vec![
                meta("quicklinks", "Quicklinks", "ql", "globe"),
                meta("snippets", "Snippets", "snip", "snippet"),
                meta("marks-catalog", "Marks", "mk", "bookmark"),
            ]),
            marks,
            quicklinks,
            snippets,
        }
    }
}

impl AsyncPluginProvider for CatalogProvider {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        (*self.triggers).clone()
    }

    fn cached_static_triggers(&self) -> Arc<Vec<PluginTriggerMeta>> {
        Arc::clone(&self.triggers)
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        if cancel.is_cancelled() {
            return Box::pin(async { Vec::new() });
        }
        let needle = ctx.terms.trim().to_lowercase();
        let cap = ctx.limit.max(1);
        let filter_pool = |pool: &[SearchItem], max: usize| -> Vec<SearchItem> {
            pool.iter()
                .filter(|i| {
                    needle.is_empty()
                        || i.id.contains(&needle)
                        || i.title.to_lowercase().contains(&needle)
                        || i.subtitle.to_lowercase().contains(&needle)
                })
                .take(max)
                .cloned()
                .collect()
        };
        let out = match ctx.trigger.as_deref() {
            Some("ql") => filter_pool(&self.quicklinks, cap),
            Some("snip") => filter_pool(&self.snippets, cap),
            Some("mk") => filter_pool(&self.marks, cap),
            None if needle.chars().count() >= 4 => filter_pool(&self.quicklinks, 6),
            _ => Vec::new(),
        };
        Box::pin(async move { out })
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        _payload: &'a str,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let msg = format!("unsupported {plugin_id}:{action_id}");
        Box::pin(async move { Err(anyhow::anyhow!(msg)) })
    }
}

fn make_item(id: &str, title: &str, text: &str, score: i64) -> SearchItem {
    SearchItem {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: text.to_owned(),
        kind: ItemKind::Plugin,
        icon_key: "plugin".to_owned(),
        path: None,
        preview_text: Some(text.to_owned()),
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::CopyText {
            text: text.to_owned(),
        },
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub fn build_apps(count: usize) -> Vec<AppEntry> {
    let cjk = [
        ("飞书云文档", "feishu"),
        ("微信开发者工具", "weixin"),
        ("终端管理器", "zhongduan"),
        ("系统监控中心", "xitong"),
    ];
    let kinds = ["Studio", "Console", "Inspector", "Navigator", "Toolkit"];
    (0..count)
        .map(|i| {
            let mut keywords = vec![format!("app{i:04}"), format!("token_{i:04}")];
            let name = if i.is_multiple_of(10) {
                let (label, py) = cjk[(i / 10) % cjk.len()];
                keywords.push(py.to_owned());
                format!("{label} {i:04}")
            } else {
                format!("SparkBench {} {i:04}", kinds[i % kinds.len()])
            };
            AppEntry {
                name,
                path: format!("/opt/spark-bench/apps/SparkBench_{i:04}.app"),
                bundle_id: Some(format!("dev.draki.bench.app{i:04}")),
                is_setting: i.is_multiple_of(25),
                keywords,
            }
        })
        .collect()
}

pub fn seed_clipboard(db_path: &Path, scale: StressScale) -> (Arc<ClipboardStore>, Duration) {
    let store = Arc::new(ClipboardStore::open(db_path).expect("open clipboard db"));
    let t0 = Instant::now();
    for i in 0..scale.record_probe {
        assert!(
            store
                .record(&format!("unpinned_{i:05} cargo test"), Some("Terminal"))
                .expect("record")
        );
    }
    let probe_dur = t0.elapsed();
    assert_eq!(store.count().expect("unpinned cap"), 1_000);

    let extra = scale.clipboard_rows.saturating_sub(1_000);
    if extra > 0 {
        let mut conn = Connection::open(db_path).expect("open bulk sqlite");
        let tx = conn.transaction().expect("begin tx");
        {
            let mut stmt = tx
                .prepare("INSERT INTO clipboard_entries (content, content_hash, preview, source_app, pinned, created_at) VALUES (?1, ?2, ?3, ?4, 1, ?5)")
                .expect("prepare");
            for i in 0..extra {
                let text = if i.is_multiple_of(8) {
                    format!("飞书剪贴板记录_{i:05} https://draki.dev/item/{i}")
                } else {
                    format!("clip_payload_{i:05} fn bench_{i}() {{}}")
                };
                stmt.execute(params![
                    text,
                    format!("pin_{i:06}"),
                    text,
                    "Code",
                    2_000_000 + i as i64
                ])
                .expect("insert");
            }
        }
        tx.commit().expect("commit");
    }
    assert_eq!(store.count().expect("clipboard rows"), scale.clipboard_rows);
    (store, probe_dur)
}

pub fn seed_catalog(root: &Path, scale: StressScale) -> (CatalogProvider, Duration) {
    let cfg = root.join("config");
    std::fs::create_dir_all(&cfg).expect("cfg dir");
    let ql_store = QuicklinkStore::new(&cfg);
    let snip_store = SnippetStore::new(&cfg);

    let t0 = Instant::now();
    for i in 0..scale.upsert_probe {
        ql_store
            .upsert(
                Some(format!("pql-{i:04}")),
                format!("Probe {i}"),
                format!("pql{i:04}"),
                format!("https://draki.dev/{i}?q={{query}}"),
            )
            .expect("ql upsert");
        snip_store
            .upsert(
                Some(format!("psn-{i:04}")),
                format!("Probe {i}"),
                vec![format!("psn{i:04}")],
                format!("body_{i}"),
            )
            .expect("snip upsert");
    }
    let upsert_dur = t0.elapsed();

    let qls: Vec<QuicklinkEntry> = (0..scale.quicklinks)
        .map(|i| QuicklinkEntry {
            id: format!("ql{i:04}"),
            name: format!("Quicklink Docs {i:04}"),
            keyword: format!("ql{i:04}"),
            url_template: format!("https://docs.draki.dev/{i:04}?q={{query}}"),
        })
        .collect();
    std::fs::write(
        ql_store.file_path(),
        serde_json::to_vec(&serde_json::json!({ "quicklinks": &qls })).expect("json"),
    )
    .expect("write ql");

    let snips: Vec<SnippetEntry> = (0..scale.snippets)
        .map(|i| SnippetEntry {
            id: format!("snip{i:04}"),
            name: format!("Snippet Template {i:04}"),
            keywords: vec![format!("snip{i:04}")],
            body: format!("const BENCH_{i:04}: usize = {i};"),
        })
        .collect();
    std::fs::write(
        snip_store.file_path(),
        serde_json::to_vec(&serde_json::json!({ "snippets": &snips })).expect("json"),
    )
    .expect("write snip");

    let profiles = scale.marks.div_ceil(26);
    let mut mark_items = Vec::with_capacity(scale.marks);
    for prof in 0..profiles {
        let prof_dir = cfg.join(format!("marks_profile_{prof:02}"));
        let mut store = MarkStore::new();
        for slot_idx in 0..26usize {
            let global_idx = prof * 26 + slot_idx;
            if global_idx >= scale.marks {
                break;
            }
            let slot = char::from(b'a' + slot_idx as u8);
            store
                .set(MarkEntry {
                    slot,
                    label: format!("Mark {global_idx:04} ({slot})"),
                    kind: if global_idx.is_multiple_of(2) {
                        MarkKind::Dir
                    } else {
                        MarkKind::Url
                    },
                    target: format!("/opt/spark-bench/marks/target_{global_idx:04}"),
                    icon_key: "bookmark".to_owned(),
                    pinned_at_ms: global_idx as u64,
                })
                .expect("set mark");
        }
        store.save(&prof_dir).expect("save mark profile");
        for m in MarkStore::load(&prof_dir).list() {
            mark_items.push(make_item(
                &format!("mark:{prof:02}:{}", m.slot),
                &m.label,
                &m.target,
                790,
            ));
        }
    }
    assert_eq!(mark_items.len(), scale.marks);

    let ql_items = ql_store
        .list()
        .into_iter()
        .map(|e| make_item(&e.id, &e.name, &e.url_template, 820))
        .collect();
    let snip_items = snip_store
        .list()
        .into_iter()
        .map(|e| make_item(&e.id, &e.name, &e.body, 810))
        .collect();

    let ws = root.join("home").join("workspace");
    std::fs::create_dir_all(&ws).expect("ws dir");
    for i in 0..80 {
        let name = if i % 10 == 0 {
            format!("飞书设计稿_{i:03}.md")
        } else {
            format!("mod_bench_{i:03}.rs")
        };
        std::fs::write(ws.join(name), format!("pub fn f_{i}() {{}}\n")).expect("write file");
    }
    (
        CatalogProvider::new(mark_items, ql_items, snip_items),
        upsert_dur,
    )
}
