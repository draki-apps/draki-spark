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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_kind_and_trigger_kind_as_str_are_stable() {
        assert_eq!(ItemKind::Application.as_str(), "app");
        assert_eq!(ItemKind::SystemSetting.as_str(), "setting");
        assert_eq!(ItemKind::Directory.as_str(), "folder");
        assert_eq!(ItemKind::Calculator.as_str(), "calc");
        assert_eq!(ItemKind::SystemCommand.as_str(), "system");
        assert_eq!(TriggerKind::default(), TriggerKind::None);
        assert_eq!(TriggerKind::None.as_str(), "none");
        assert_eq!(TriggerKind::WebDuckDuckGo.as_str(), "duckduckgo");
        assert_eq!(TriggerKind::WebCustom.as_str(), "web");
        assert_eq!(TriggerKind::Calculator.as_str(), "calc");
    }

    #[test]
    fn utf8_cjk_emoji_and_boundary_values_round_trip() {
        let item = SearchItem {
            id: "插件:🔍".to_owned(),
            title: "中文标题 日本語 한국어 🚀".to_owned(),
            subtitle: "路径/目录 — test".to_owned(),
            kind: ItemKind::Plugin,
            icon_key: "plugin".to_owned(),
            path: None,
            preview_text: Some("第一行\n第二行\t✅".to_owned()),
            badge: Some("新".to_owned()),
            autocomplete: Some("查询 ".to_owned()),
            score: i64::MIN,
            primary_action: ItemAction::ExecutePlugin {
                plugin_id: "p1".to_owned(),
                action_id: "run".to_owned(),
                payload: "参数=值&x=1".to_owned(),
            },
            secondary_actions: vec![NamedAction::new(
                "copy",
                "复制",
                "⌘C",
                ItemAction::PasteText {
                    text: "粘贴内容 ✨".to_owned(),
                },
            )],
            control: None,
        };
        let badge = TriggerBadge {
            kind: TriggerKind::Plugin,
            keyword: "查".to_owned(),
            label: "搜索".to_owned(),
            icon_key: "search".to_owned(),
            accent_hex: "#4f46e5".to_owned(),
            placeholder: "输入关键词…".to_owned(),
            plugin_id: None,
        };
        let badge_json = serde_json::to_string(&badge).unwrap();
        assert!(!badge_json.contains("plugin_id"));
        let response = QueryResponse {
            generation: u64::MAX,
            trigger_badge: Some(badge),
            items: vec![item],
            status_hint: "完成".to_owned(),
        };
        let json = serde_json::to_string(&response).unwrap();
        let decoded: QueryResponse = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, response);

        let ctx = QueryContext {
            generation: u64::MAX,
            raw_query: "查 你好世界".to_owned(),
            trigger: Some("查".to_owned()),
            terms: "你好世界".to_owned(),
            limit: 50,
        };
        let ctx_back: QueryContext =
            serde_json::from_str(&serde_json::to_string(&ctx).unwrap()).unwrap();
        assert_eq!(ctx_back, ctx);
    }
}
