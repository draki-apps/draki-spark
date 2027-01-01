//! Search result rows, actions, and query payloads.

use serde::{Deserialize, Serialize};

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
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
    /// Opens the System Settings pane for one OS permission without closing search.
    RequestOsPermission {
        permission_id: String,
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
