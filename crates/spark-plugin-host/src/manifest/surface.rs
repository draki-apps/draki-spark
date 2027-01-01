//! Declarative context tabs, view modes, and static context-menu actions.

use serde::Deserialize;

/// Optional `[context]` table describing when a plugin belongs in the context UI.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ContextManifest {
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default)]
    pub require_context: bool,
    #[serde(default)]
    pub tab_order: i32,
}

/// One named mode inside `[views]`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ViewModeManifest {
    pub id: String,
    pub label: String,
}

/// Optional `[views]` table.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ViewsManifest {
    pub default: String,
    #[serde(default)]
    pub modes: Vec<ViewModeManifest>,
}

/// One `[[provides.context_actions]]` row.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ContextActionManifest {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub icon_key: Option<String>,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub action_id: Option<String>,
}
