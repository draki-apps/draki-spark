//! Shared pure-data domain models, structured-concurrency `TaskScope`, and async plugin traits.

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

/// Structured concurrency lifecycle primitive (RAII cancellation + task draining).
#[derive(Clone, Default)]
pub struct TaskScope {
    token: CancellationToken,
    tracker: TaskTracker,
}

impl TaskScope {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn child(&self) -> Self {
        Self {
            token: self.token.child_token(),
            tracker: TaskTracker::new(),
        }
    }

    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    pub fn cancel(&self) {
        self.token.cancel();
    }

    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tracker.spawn(future)
    }

    pub async fn close(&self) {
        self.token.cancel();
        self.tracker.close();
        self.tracker.wait().await;
    }
}

/// Trait for async resources that support graceful cancellation and task draining.
pub trait AsyncClose {
    fn close(&self) -> impl Future<Output = ()> + Send;
}

/// Semantic category of a launcher result row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Application,
    SystemSetting,
    File,
    Directory,
    WebSearch,
    Calculator,
    Clipboard,
    SystemCommand,
    Plugin,
}

impl ItemKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Application => "app",
            Self::SystemSetting => "setting",
            Self::File => "file",
            Self::Directory => "folder",
            Self::WebSearch => "web",
            Self::Calculator => "calc",
            Self::Clipboard => "clipboard",
            Self::SystemCommand => "system",
            Self::Plugin => "plugin",
        }
    }
}

/// Active keyword trigger mode shown as an animated logo pill in the search bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TriggerKind {
    #[default]
    None,
    WebGoogle,
    WebDuckDuckGo,
    WebGitHub,
    WebWiki,
    WebYoutube,
    WebCustom,
    Files,
    Clipboard,
    Calculator,
    Plugin,
}

impl TriggerKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::WebGoogle => "google",
            Self::WebDuckDuckGo => "duckduckgo",
            Self::WebGitHub => "github",
            Self::WebWiki => "wiki",
            Self::WebYoutube => "youtube",
            Self::WebCustom => "web",
            Self::Files => "files",
            Self::Clipboard => "clipboard",
            Self::Calculator => "calc",
            Self::Plugin => "plugin",
        }
    }
}

/// Visual pill metadata rendered by the native GPUI shell when a keyword trigger activates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggerBadge {
    pub kind: TriggerKind,
    pub keyword: String,
    pub label: String,
    pub icon_key: String,
    pub accent_hex: String,
    pub placeholder: String,
}

/// Concrete host action triggered by activating an item or secondary shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemAction {
    OpenUrl {
        url: String,
    },
    OpenPath {
        path: String,
    },
    OpenWithApp {
        path: String,
        app: String,
    },
    RevealInFinder {
        path: String,
    },
    CopyText {
        text: String,
    },
    CopyPath {
        path: String,
    },
    PasteText {
        text: String,
    },
    CompleteQuery {
        query: String,
    },
    RunSystemCommand {
        command_id: String,
    },
    ExecutePlugin {
        plugin_id: String,
        action_id: String,
        payload: String,
    },
}

/// One labeled option inside an inline [`ItemControl::Choices`] control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlChoice {
    pub value: String,
    pub label: String,
    pub action: ItemAction,
}

/// Inline toggle or segmented control rendered on a result row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ItemControl {
    Toggle {
        checked: bool,
        action: ItemAction,
    },
    Choices {
        selected: String,
        options: Vec<ControlChoice>,
    },
}

/// Named action displayed in the flat action drawer or modifier-key footer hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedAction {
    pub id: String,
    pub label: String,
    pub shortcut_hint: String,
    #[serde(default)]
    pub icon_key: Option<String>,
    pub action: ItemAction,
}

impl NamedAction {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        shortcut_hint: impl Into<String>,
        action: ItemAction,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            shortcut_hint: shortcut_hint.into(),
            icon_key: None,
            action,
        }
    }

    pub fn with_icon(mut self, icon_key: impl Into<String>) -> Self {
        self.icon_key = Some(icon_key.into());
        self
    }
}

/// Unified pure-data search result rendered by the native GPUI host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub kind: ItemKind,
    pub icon_key: String,
    pub path: Option<String>,
    pub preview_text: Option<String>,
    pub badge: Option<String>,
    pub autocomplete: Option<String>,
    pub score: i64,
    pub primary_action: ItemAction,
    pub secondary_actions: Vec<NamedAction>,
    #[serde(default)]
    pub control: Option<ItemControl>,
}

/// Parsed query routed across built-in providers and async WASM plugins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryContext {
    pub generation: u64,
    pub raw_query: String,
    pub trigger: Option<String>,
    pub terms: String,
    pub limit: usize,
}

/// Aggregated response produced by [`crate::engine::SparkEngine`] for a query generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryResponse {
    pub generation: u64,
    pub trigger_badge: Option<TriggerBadge>,
    pub items: Vec<SearchItem>,
    pub status_hint: String,
}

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
    use super::{
        ControlChoice, ItemAction, ItemControl, ItemKind, NamedAction, PluginActionOutcome,
        SearchItem,
    };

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
