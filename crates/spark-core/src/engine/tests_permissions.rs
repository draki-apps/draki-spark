use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tokio_util::sync::CancellationToken;

use super::test_support::{empty_engine, sample_item};
use crate::model::{
    AsyncPluginProvider, ItemAction, PluginActionOutcome, QueryContext, SearchItem,
};
use crate::permissions::{OsPermissionStatus, PermissionState};

struct CountingPlugin {
    queries: Arc<AtomicUsize>,
}

impl AsyncPluginProvider for CountingPlugin {
    fn static_triggers(&self) -> Vec<crate::model::PluginTriggerMeta> {
        vec![crate::model::PluginTriggerMeta {
            plugin_id: "window-manager".to_string(),
            name: "Window Manager".to_string(),
            trigger: "wm".to_string(),
            icon_key: "app-window".to_string(),
            accent_hex: "#0A84FF".to_string(),
            placeholder: "Window command".to_string(),
            debounce_ms: 40,
        }]
    }

    fn required_os_permissions(&self, keyword: &str) -> Option<(String, String, Vec<String>)> {
        if keyword.eq_ignore_ascii_case("wm") {
            Some((
                "window-manager".to_string(),
                "Window Manager".to_string(),
                vec!["accessibility".to_string()],
            ))
        } else {
            None
        }
    }

    fn query<'a>(
        &'a self,
        _context: QueryContext,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        self.queries.fetch_add(1, Ordering::SeqCst);
        let item = sample_item("window-manager:tile", 20);
        Box::pin(async move { vec![item] })
    }

    fn execute<'a>(
        &'a self,
        _plugin_id: &'a str,
        _action_id: &'a str,
        _payload: &'a str,
        _cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        Box::pin(async { Ok(PluginActionOutcome::default()) })
    }
}

fn accessibility(status: PermissionState) -> OsPermissionStatus {
    OsPermissionStatus {
        id: "accessibility".to_string(),
        title_en: "Accessibility".to_string(),
        title_zh: "辅助功能".to_string(),
        description_en: "Required for window tiling.".to_string(),
        description_zh: "窗口管理必需。".to_string(),
        features_en: "Window Manager".to_string(),
        features_zh: "Window Manager".to_string(),
        status,
        settings_url: String::new(),
    }
}

fn engine_with(status: PermissionState) -> (super::SparkEngine, Arc<AtomicUsize>) {
    let queries = Arc::new(AtomicUsize::new(0));
    let engine = empty_engine(Arc::new(CountingPlugin {
        queries: Arc::clone(&queries),
    }));
    *engine
        .test_os_statuses
        .lock()
        .expect("permission probe poisoned") = Some(vec![accessibility(status)]);
    (engine, queries)
}

#[tokio::test]
async fn missing_permission_short_circuits_before_plugin_query() {
    let (engine, queries) = engine_with(PermissionState::Missing);
    let response = engine.search("wm tile", 10).await;
    assert_eq!(queries.load(Ordering::SeqCst), 0, "wasm query must not run");
    let badge = response.trigger_badge.expect("trigger badge");
    assert_eq!(badge.label, "Window Manager");
    assert_eq!(badge.keyword, "wm");
    assert_eq!(response.items.len(), 1);
    let item = &response.items[0];
    assert_eq!(item.id, "permission-guide:window-manager:accessibility");
    assert_eq!(item.score, 95_000);
    assert!(matches!(
        &item.primary_action,
        ItemAction::RequestOsPermission { permission_id } if permission_id == "accessibility"
    ));
    assert!(
        item.title == "Grant Accessibility for Window Manager"
            || item.title == "授予「辅助功能」权限以使用Window Manager"
    );
}

#[tokio::test]
async fn granted_permission_still_queries_the_plugin() {
    let (engine, queries) = engine_with(PermissionState::Granted);
    let response = engine.search("wm tile", 10).await;
    assert_eq!(queries.load(Ordering::SeqCst), 1);
    assert!(
        response
            .items
            .iter()
            .any(|item| item.id == "window-manager:tile")
    );
    assert!(
        response
            .items
            .iter()
            .all(|item| !item.id.starts_with("permission-guide:"))
    );
}
