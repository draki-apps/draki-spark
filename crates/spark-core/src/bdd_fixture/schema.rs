//! JSON schema types for deterministic BDD I/O fixtures.
//!
//! Every field carries `#[serde(default)]` so scenario fixtures only declare the
//! capabilities they exercise.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::stores::MarkEntry;

/// Root fixture document loaded from `SPARK_BDD_FIXTURE`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BddFixture {
    pub host_os: Option<String>,
    pub home_dir: Option<String>,
    pub apps: Option<Vec<FixtureApp>>,
    pub active_context: Option<FixtureContext>,
    pub browser_tabs: Option<Vec<FixtureBrowserTab>>,
    pub exec_stubs: Vec<FixtureExecStub>,
    pub os_permissions: Option<BTreeMap<String, String>>,
    pub ax_windows: Option<Vec<FixtureWindow>>,
    pub ax_menus: Option<Vec<FixtureMenuItem>>,
    pub secrets: Option<BTreeMap<String, String>>,
    pub ocr_text: Option<String>,
    pub picked_color: Option<String>,
    pub clipboard_seed: Vec<String>,
    pub marks_seed: Vec<MarkEntry>,
    pub recorded_actions: Vec<RecordedAction>,
}

/// Deterministic application catalog row.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureApp {
    pub name: String,
    pub path: String,
    pub bundle_id: Option<String>,
    pub is_setting: bool,
    pub keywords: Vec<String>,
}

/// Deterministic frontmost app, directory, selection, and text-focus state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureContext {
    pub frontmost_pid: Option<i32>,
    pub frontmost_app: Option<String>,
    pub frontmost_bundle_id: Option<String>,
    pub active_dir: Option<String>,
    pub selected_files: Vec<String>,
    pub text_field_focused: bool,
    pub active_browser_tab: Option<FixtureBrowserTab>,
}

/// Deterministic live browser tab entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureBrowserTab {
    pub browser: String,
    #[serde(alias = "window_index")]
    pub window_id: u32,
    pub tab_index: u32,
    pub title: String,
    pub url: String,
    #[serde(alias = "is_active")]
    pub active: bool,
    pub html: Option<String>,
}

/// Deterministic CLI response for `spark-cap-exec`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureExecStub {
    pub program: String,
    pub args_contains: Vec<String>,
    pub args_exact: Option<Vec<String>>,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub stateful_key: Option<String>,
}

/// Output returned when a [`FixtureExecStub`] matches an exec invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecStubMatch {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Deterministic Accessibility window entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureWindow {
    pub window_id: u32,
    pub pid: i32,
    pub app_name: String,
    pub bundle_id: String,
    pub title: String,
    pub minimized: bool,
    pub focused: bool,
}

/// Deterministic Accessibility menu-bar item entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FixtureMenuItem {
    pub path: Vec<String>,
    pub shortcut: Option<String>,
    pub enabled: bool,
}

impl Default for FixtureMenuItem {
    fn default() -> Self {
        Self {
            path: Vec::new(),
            shortcut: None,
            enabled: true,
        }
    }
}

/// Side-effect log entry captured while a fixture runtime is active.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedAction {
    Exec {
        program: String,
        args: Vec<String>,
        exit_code: i32,
    },
    FocusWindow {
        pid: i32,
        window_id: u32,
        title: String,
    },
    ApplyWindowPreset {
        pid: i32,
        preset: String,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    SetWindowFrame {
        pid: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    InvokeMenu {
        pid: i32,
        index_path: Vec<usize>,
        title_path: Vec<String>,
    },
    FocusBrowserTab {
        browser: String,
        window_id: u32,
        tab_index: u32,
        url: String,
    },
    RequestPermission {
        permission_id: String,
    },
    OpenUrl {
        url: String,
    },
}
