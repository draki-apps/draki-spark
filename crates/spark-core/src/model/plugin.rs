//! Async plugin provider surface.

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use super::{QueryContext, SearchItem};

/// Static trigger metadata exposed by a WASM plugin manifest without waking its Wasm instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginTriggerMeta {
    pub plugin_id: String,
    pub name: String,
    pub trigger: String,
    pub icon_key: String,
    pub accent_hex: String,
    pub placeholder: String,
    pub debounce_ms: u64,
}

/// Result returned when executing a plugin-owned action.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PluginActionOutcome {
    pub close_launcher: bool,
    pub toast: Option<String>,
    pub copy_text: Option<String>,
    pub open_url: Option<String>,
    pub replace_query: Option<String>,
    #[serde(default)]
    pub refresh_results: bool,
}

/// Async, cancellation-aware interface implemented by `spark-plugin-host` and consumed by `spark-core`.
pub trait AsyncPluginProvider: Send + Sync {
    /// Returns static manifest triggers for zero-wakeup routing.
    fn static_triggers(&self) -> Vec<PluginTriggerMeta>;

    /// Shared snapshot of static manifest triggers when backed by an internal cache.
    fn cached_static_triggers(&self) -> std::sync::Arc<Vec<PluginTriggerMeta>> {
        std::sync::Arc::new(self.static_triggers())
    }

    /// Executes matching plugins asynchronously and returns pure-data [`SearchItem`]s.
    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>>;

    /// Runs a plugin-owned action asynchronously.
    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>>;

    /// OS permissions required before this trigger may wake plugins.
    ///
    /// Returns `(plugin_id, plugin_name, permission_ids)`, or `None` when nothing is required.
    fn required_os_permissions(&self, _trigger: &str) -> Option<(String, String, Vec<String>)> {
        None
    }
}

/// Null Object implementation of [`AsyncPluginProvider`] for standalone tests or plugin-disabled runs.
#[derive(Debug, Clone, Copy, Default)]
pub struct DummyPluginProvider;

impl AsyncPluginProvider for DummyPluginProvider {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        Vec::new()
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
        let msg = format!("no plugin host attached for `{plugin_id}:{action_id}`");
        Box::pin(async move { Err(anyhow::anyhow!(msg)) })
    }
}

#[cfg(test)]
mod tests {
    use super::PluginActionOutcome;
    use crate::model::{ControlChoice, ItemAction, ItemControl, ItemKind, NamedAction, SearchItem};

    #[test]
    fn named_action_icon_defaults_to_none_and_with_icon_sets_it() {
        let action = NamedAction::new(
            "copy",
            "Copy",
            "⌘C",
            ItemAction::CopyText {
                text: "hi".to_owned(),
            },
        );
        assert_eq!(action.icon_key, None);
        let icon = action.with_icon("copy");
        assert_eq!(icon.icon_key.as_deref(), Some("copy"));
    }

    #[test]
    fn item_control_and_outcome_serde_round_trip() {
        let toggle = ItemControl::Toggle {
            checked: true,
            action: ItemAction::OpenWithApp {
                path: "/tmp/a".to_owned(),
                app: "Terminal".to_owned(),
            },
        };
        let toggle_json = serde_json::to_string(&toggle).unwrap();
        assert!(toggle_json.contains("\"type\":\"toggle\""));
        assert!(toggle_json.contains("\"open_with_app\""));
        let toggle_back: ItemControl = serde_json::from_str(&toggle_json).unwrap();
        assert_eq!(toggle_back, toggle);

        let choices = ItemControl::Choices {
            selected: "dark".to_owned(),
            options: vec![ControlChoice {
                value: "light".to_owned(),
                label: "Light".to_owned(),
                action: ItemAction::CopyText {
                    text: "light".to_owned(),
                },
            }],
        };
        let choices_json = serde_json::to_string(&choices).unwrap();
        assert!(choices_json.contains("\"type\":\"choices\""));
        let choices_back: ItemControl = serde_json::from_str(&choices_json).unwrap();
        assert_eq!(choices_back, choices);

        let outcome = PluginActionOutcome {
            close_launcher: false,
            refresh_results: true,
            toast: Some("updated".to_owned()),
            ..PluginActionOutcome::default()
        };
        let outcome_json = serde_json::to_string(&outcome).unwrap();
        let outcome_back: PluginActionOutcome = serde_json::from_str(&outcome_json).unwrap();
        assert_eq!(outcome_back, outcome);
        let legacy: PluginActionOutcome = serde_json::from_str(
            r#"{"close_launcher":true,"toast":null,"copy_text":null,"open_url":null,"replace_query":null}"#,
        )
        .unwrap();
        assert!(!legacy.refresh_results);

        let item_json = r#"{
            "id":"1",
            "title":"T",
            "subtitle":"",
            "kind":"file",
            "icon_key":"file",
            "path":null,
            "preview_text":null,
            "badge":null,
            "autocomplete":null,
            "score":1,
            "primary_action":{"type":"copy_text","text":"x"},
            "secondary_actions":[{"id":"c","label":"Copy","shortcut_hint":"","action":{"type":"copy_text","text":"x"}}]
        }"#;
        let item: SearchItem = serde_json::from_str(item_json).unwrap();
        assert!(item.control.is_none());
        assert_eq!(item.kind, ItemKind::File);
        assert!(item.secondary_actions[0].icon_key.is_none());
    }
}
