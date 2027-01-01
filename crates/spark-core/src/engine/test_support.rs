use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio_util::sync::CancellationToken;

use super::SparkEngine;
use crate::apps::{AppEntry, AppIndex};
use crate::clipboard::ClipboardStore;
use crate::model::{
    AsyncPluginProvider, ItemAction, ItemKind, PluginActionOutcome, PluginTriggerMeta,
    QueryContext, SearchItem,
};

pub(super) fn empty_engine(plugins: Arc<dyn AsyncPluginProvider>) -> SparkEngine {
    let clipboard = Arc::new(ClipboardStore::open_in_memory().expect("memory clipboard"));
    SparkEngine::with_apps(
        AppIndex::from_entries(Vec::<AppEntry>::new()),
        clipboard,
        plugins,
    )
}

pub(super) fn sample_item(id: &str, score: i64) -> SearchItem {
    SearchItem {
        id: id.to_string(),
        title: id.to_string(),
        subtitle: String::new(),
        kind: ItemKind::Plugin,
        icon_key: "plugin".to_string(),
        path: None,
        preview_text: None,
        badge: None,
        autocomplete: None,
        score,
        primary_action: ItemAction::CopyText {
            text: id.to_string(),
        },
        secondary_actions: Vec::new(),

        control: None,
    }
}

pub(super) fn trigger(plugin_id: &str, keyword: &str) -> PluginTriggerMeta {
    PluginTriggerMeta {
        plugin_id: plugin_id.to_string(),
        name: plugin_id.to_string(),
        trigger: keyword.to_string(),
        icon_key: "plugin".to_string(),
        accent_hex: "#111111".to_string(),
        placeholder: "Search".to_string(),
        debounce_ms: 40,
    }
}

pub(super) struct StaticPlugin {
    pub(super) triggers: Vec<PluginTriggerMeta>,
    pub(super) items: Vec<SearchItem>,
}

impl AsyncPluginProvider for StaticPlugin {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        self.triggers.clone()
    }

    fn query<'a>(
        &'a self,
        _context: QueryContext,
        _cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        let items = self.items.clone();
        Box::pin(async move { items })
    }

    fn execute<'a>(
        &'a self,
        _plugin_id: &'a str,
        _action_id: &'a str,
        payload: &'a str,
        _cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>
    {
        let payload = payload.to_string();
        Box::pin(async move {
            Ok(PluginActionOutcome {
                toast: Some(payload),
                ..PluginActionOutcome::default()
            })
        })
    }
}

pub(super) struct SlowPlugin {
    pub(super) started: Arc<AtomicUsize>,
    pub(super) delay: Duration,
}

impl AsyncPluginProvider for SlowPlugin {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        vec![trigger("slow", "slow")]
    }

    fn query<'a>(
        &'a self,
        context: QueryContext,
        cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        let started = Arc::clone(&self.started);
        let delay = self.delay;
        let item = sample_item(&format!("slow:{}", context.terms), 10);
        Box::pin(async move {
            started.fetch_add(1, Ordering::SeqCst);
            tokio::select! {
                _ = cancel.cancelled() => Vec::new(),
                _ = tokio::time::sleep(delay) => vec![item],
            }
        })
    }

    fn execute<'a>(
        &'a self,
        _plugin_id: &'a str,
        _action_id: &'a str,
        _payload: &'a str,
        _cancel: CancellationToken,
    ) -> std::pin::Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>
    {
        Box::pin(async { Ok(PluginActionOutcome::default()) })
    }
}
