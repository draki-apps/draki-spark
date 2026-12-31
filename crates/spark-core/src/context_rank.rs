//! Context-aware summon detection, plugin hotkey bindings, lazy empty-state rows, and smart ranking.
//!
//! Empty-state construction is pure: no filesystem, SQLite, WASM, or process work. The only host
//! probe is [`detect_summon_context`], which is hard-capped at 80ms so opening Spark stays instant.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(80);

const LATCH_BOOST: i64 = 5_000;
const EXACT_TITLE_BOOST: i64 = 3_200;
const PREFIX_TITLE_BOOST: i64 = 1_800;
const USAGE_BOOST_CAP: i64 = 1_200;

const SCORE_CLIPBOARD_FOCUSED: i64 = 20_000;
const SCORE_SNIPPETS_FOCUSED: i64 = 19_000;
const SCORE_AI: i64 = 18_000;
const SCORE_WEB: i64 = 17_000;
const SCORE_FILES: i64 = 16_000;
const SCORE_CLIPBOARD: i64 = 15_000;
const SCORE_SNIPPETS: i64 = 14_000;
const SCORE_PLUGIN_BASE: i64 = 13_000;
const SCORE_PLUGIN_STEP: i64 = 10;

const BADGE_DRILL: &str = "→";
const BADGE_PASTE: &str = "→ Paste";
const OPEN_HINT: &str = "Press → or Enter to open";

const HOTKEY_FILE: &str = "plugin_hotkeys.json";

/// Snapshot of the focused UI element at the moment Spark is summoned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonContext {
    pub focused_in_text_input: bool,
    pub frontmost_app: Option<String>,
    /// Finder child to keep visible while browsing its parent directory.
    ///
    /// `#[serde(default)]` keeps older snapshots and `SummonContext { .. }` updates working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_path: Option<String>,
}

/// Returns whether an accessibility role is an editable text control.
///
/// Accepts AX roles (`AXTextField`, `AXTextArea`, `AXComboBox`, `AXSearchField`,
/// `AXSecureTextField`, `AXTextView`) and the same names without the `AX` prefix or
/// with spaces (`text field`).
pub fn is_text_input_role(role: &str) -> bool {
    let compact: String = role
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let key = compact.strip_prefix("ax").unwrap_or(compact.as_str());
    matches!(
        key,
        "textfield"
            | "textarea"
            | "combobox"
            | "searchfield"
            | "securetextfield"
            | "textview"
            | "editabletext"
            | "textinput"
    )
}

/// Best-effort focus probe. Never blocks the caller for more than 80ms.
///
/// On macOS this asks System Events for the frontmost app and the focused element's
/// accessibility role. Permission denial, probe failure, timeout, and non-macOS hosts
/// all resolve to [`SummonContext::default`] (`focused_in_text_input = false`).
pub async fn detect_summon_context() -> SummonContext {
    #[cfg(target_os = "macos")]
    {
        match tokio::time::timeout(FOCUS_PROBE_TIMEOUT, query_macos_focus()).await {
            Ok(Ok(ctx)) => ctx,
            Ok(Err(_)) | Err(_) => SummonContext::default(),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        match tokio::time::timeout(FOCUS_PROBE_TIMEOUT, async { SummonContext::default() }).await {
            Ok(ctx) => ctx,
            Err(_) => SummonContext::default(),
        }
    }
}

/// Dedicated global hotkey that jumps straight into a plugin trigger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHotkeyBinding {
    pub plugin_id: String,
    pub label: String,
    pub trigger: String,
    pub shortcut: String,
    pub enabled: bool,
}

/// Persisted plugin hotkey table (`<config_dir>/plugin_hotkeys.json`).
#[derive(Debug, Clone)]
pub struct PluginHotkeyStore {
    path: PathBuf,
    bindings: Vec<PluginHotkeyBinding>,
}

impl PluginHotkeyStore {
    /// Loads bindings from disk, or seeds clipboard / snippets / AI presets.
    ///
    /// Clipboard is enabled. Its shortcut is `Alt+Cmd+V` on macOS and `Ctrl+Shift+V`
    /// elsewhere. Snippets (`Alt+Cmd+S`) and AI (`Alt+Cmd+G`) are present but disabled.
    pub fn load_or_default(config_dir: &Path) -> Self {
        let path = config_dir.join(HOTKEY_FILE);
        let bindings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<PluginHotkeyBinding>>(&raw).ok())
            .map(sanitize_bindings)
            .filter(|bindings| !bindings.is_empty())
            .unwrap_or_else(default_bindings);
        Self { path, bindings }
    }

    pub fn bindings(&self) -> &[PluginHotkeyBinding] {
        &self.bindings
    }

    pub fn enabled_bindings(&self) -> Vec<PluginHotkeyBinding> {
        self.bindings
            .iter()
            .filter(|binding| binding.enabled)
            .cloned()
            .collect()
    }

    /// Updates the shortcut and enabled flag for `plugin_id`, creating a row when needed.
    pub fn set_binding(
        &mut self,
        plugin_id: &str,
        shortcut: &str,
        enabled: bool,
    ) -> anyhow::Result<()> {
        let plugin_id = plugin_id.trim();
        let shortcut = shortcut.trim();
        if plugin_id.is_empty() {
            bail!("plugin_id must not be empty");
        }
        if shortcut.is_empty() {
            bail!("shortcut must not be empty");
        }

        let mut updated = self.clone();
        if let Some(existing) = updated
            .bindings
            .iter_mut()
            .find(|binding| binding.plugin_id == plugin_id)
        {
            existing.shortcut = shortcut.to_string();
            existing.enabled = enabled;
        } else {
            updated.bindings.push(PluginHotkeyBinding {
                plugin_id: plugin_id.to_string(),
                label: plugin_id.to_string(),
                trigger: format!("{plugin_id} "),
                shortcut: shortcut.to_string(),
                enabled,
            });
        }
        updated.persist()?;
        *self = updated;
        Ok(())
    }

    /// Maps a host hotkey id `plugin:<plugin_id>` to that plugin's trigger text.
    pub fn trigger_for_hotkey_id(&self, hotkey_id: &str) -> Option<&str> {
        let plugin_id = hotkey_id.strip_prefix("plugin:")?;
        if plugin_id.is_empty() {
            return None;
        }
        self.bindings
            .iter()
            .find(|binding| binding.plugin_id == plugin_id)
            .map(|binding| binding.trigger.as_str())
    }

    fn persist(&self) -> anyhow::Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create plugin hotkey directory {}",
                    parent.display()
                )
            })?;
        }
        let mut payload = serde_json::to_string_pretty(&self.bindings)
            .context("failed to serialize plugin hotkeys")?;
        payload.push('\n');
        std::fs::write(&self.path, payload.as_bytes()).with_context(|| {
            format!("failed to write plugin hotkeys to {}", self.path.display())
        })?;
        Ok(())
    }
}

/// Lightweight drill-down rows for an empty query. Performs no I/O.
///
/// When the summon happened inside a text field and clipboard is enabled, Clipboard History
/// is row 1 (`score = 20_000`, badge `→ Paste`) and Snippets, if enabled, is row 2
/// (`score = 19_000`). Otherwise the core triggers lead: AI Chat, Web Search, Browse Files
/// (only when `files_enabled`), then Clipboard History and each enabled plugin trigger.
pub fn build_lazy_empty_state_items(
    ctx: &SummonContext,
    enabled_triggers: &[PluginTriggerMeta],
    clipboard_enabled: bool,
    snippets_enabled: bool,
    files_enabled: bool,
) -> Vec<SearchItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let paste_priority = ctx.focused_in_text_input && clipboard_enabled;

    if paste_priority {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:cb",
                title: "Clipboard History",
                kind: ItemKind::Clipboard,
                icon_key: "clipboard",
                keyword_label: "cb",
                score: SCORE_CLIPBOARD_FOCUSED,
                badge: BADGE_PASTE,
                trigger: "cb",
            },
        );
    }
    if ctx.focused_in_text_input && snippets_enabled {
        push_builtin(&mut items, &mut seen, snippets_row(SCORE_SNIPPETS_FOCUSED));
    }

    push_builtin(
        &mut items,
        &mut seen,
        BuiltinDrill {
            id: "empty:gpt",
            title: "AI Chat",
            kind: ItemKind::SystemCommand,
            icon_key: "sparkles",
            keyword_label: "gpt",
            score: SCORE_AI,
            badge: BADGE_DRILL,
            trigger: "gpt",
        },
    );
    push_builtin(
        &mut items,
        &mut seen,
        BuiltinDrill {
            id: "empty:gg",
            title: "Web Search",
            kind: ItemKind::WebSearch,
            icon_key: "search",
            keyword_label: "gg / ddg",
            score: SCORE_WEB,
            badge: BADGE_DRILL,
            trigger: "gg",
        },
    );
    if files_enabled {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:files",
                title: "Browse Files",
                kind: ItemKind::Directory,
                icon_key: "folder",
                keyword_label: "~",
                score: SCORE_FILES,
                badge: BADGE_DRILL,
                trigger: "~",
            },
        );
    }

    if clipboard_enabled && !paste_priority {
        push_builtin(
            &mut items,
            &mut seen,
            BuiltinDrill {
                id: "empty:cb",
                title: "Clipboard History",
                kind: ItemKind::Clipboard,
                icon_key: "clipboard",
                keyword_label: "cb",
                score: SCORE_CLIPBOARD,
                badge: BADGE_DRILL,
                trigger: "cb",
            },
        );
    }
    if snippets_enabled && !ctx.focused_in_text_input {
        push_builtin(&mut items, &mut seen, snippets_row(SCORE_SNIPPETS));
    }

    let mut plugin_score = SCORE_PLUGIN_BASE;
    for meta in enabled_triggers {
        let trigger = meta.trigger.trim();
        if trigger.is_empty() {
            continue;
        }
        let key = normalize_trigger_key(trigger);
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        let query = format!("{trigger} ");
        items.push(SearchItem {
            id: format!("empty:plugin:{}", meta.plugin_id),
            title: meta.name.clone(),
            subtitle: format!("{trigger} · {OPEN_HINT}"),
            kind: ItemKind::Plugin,
            icon_key: meta.icon_key.clone(),
            path: None,
            preview_text: None,
            badge: Some(BADGE_DRILL.to_string()),
            autocomplete: Some(query.clone()),
            score: plugin_score,
            primary_action: ItemAction::CompleteQuery { query },
            secondary_actions: Vec::new(),

            control: None,
        });
        plugin_score = plugin_score.saturating_sub(SCORE_PLUGIN_STEP);
    }

    items.sort_by(cmp_ranked_items);
    items
}

/// Re-scores `items` in place and sorts them deterministically.
///
/// Boosts stack on the provider score:
/// - keyword latch (`latched_id`) adds `+5_000`
/// - exact title match adds `+3_200`; a prefix match adds `+1_800` (not both)
/// - usage adds `((count + 1).ln() * 250)` capped at `+1_200`
///
/// The cap keeps history from outranking an exact or prefix title hit on equal base scores,
/// and the latch boost stays above exact-plus-max-usage. Ties break by score descending,
/// then shorter title, then title lexicographically. The sort is stable.
pub fn rank_items_smart(
    items: &mut [SearchItem],
    query: &str,
    latched_id: Option<&str>,
    usage_counts: &HashMap<String, u32>,
) {
    for item in items.iter_mut() {
        let mut boost = title_boost(&item.title, query);
        if latched_id == Some(item.id.as_str()) {
            boost = boost.saturating_add(LATCH_BOOST);
        }
        if let Some(count) = usage_counts.get(&item.id) {
            boost = boost.saturating_add(bounded_usage_boost(*count));
        }
        item.score = item.score.saturating_add(boost);
    }
    items.sort_by(cmp_ranked_items);
}

fn cmp_ranked_items(left: &SearchItem, right: &SearchItem) -> std::cmp::Ordering {
    right
        .score
        .cmp(&left.score)
        .then_with(|| left.title.chars().count().cmp(&right.title.chars().count()))
        .then_with(|| left.title.cmp(&right.title))
}

fn title_boost(title: &str, query: &str) -> i64 {
    let query = query.trim();
    if query.is_empty() {
        return 0;
    }
    let title = title.trim();
    if title.eq_ignore_ascii_case(query) {
        EXACT_TITLE_BOOST
    } else if title
        .to_ascii_lowercase()
        .starts_with(&query.to_ascii_lowercase())
    {
        PREFIX_TITLE_BOOST
    } else {
        0
    }
}

fn bounded_usage_boost(count: u32) -> i64 {
    let raw = ((f64::from(count) + 1.0).ln() * 250.0) as i64;
    raw.clamp(0, USAGE_BOOST_CAP)
}

struct BuiltinDrill {
    id: &'static str,
    title: &'static str,
    kind: ItemKind,
    icon_key: &'static str,
    keyword_label: &'static str,
    score: i64,
    badge: &'static str,
    trigger: &'static str,
}

fn snippets_row(score: i64) -> BuiltinDrill {
    BuiltinDrill {
        id: "empty:snip",
        title: "Snippets",
        kind: ItemKind::Plugin,
        icon_key: "snippet",
        keyword_label: "snip",
        score,
        badge: BADGE_DRILL,
        trigger: "snip",
    }
}

fn push_builtin(items: &mut Vec<SearchItem>, seen: &mut HashSet<String>, row: BuiltinDrill) {
    let key = normalize_trigger_key(row.trigger);
    if key.is_empty() || !seen.insert(key) {
        return;
    }
    let query = format!("{} ", row.trigger);
    items.push(SearchItem {
        id: row.id.to_string(),
        title: row.title.to_string(),
        subtitle: format!("{} · {OPEN_HINT}", row.keyword_label),
        kind: row.kind,
        icon_key: row.icon_key.to_string(),
        path: None,
        preview_text: None,
        badge: Some(row.badge.to_string()),
        autocomplete: Some(query.clone()),
        score: row.score,
        primary_action: ItemAction::CompleteQuery { query },
        secondary_actions: Vec::new(),

        control: None,
    });
}

fn normalize_trigger_key(trigger: &str) -> String {
    trigger.trim().to_ascii_lowercase()
}

fn default_bindings() -> Vec<PluginHotkeyBinding> {
    vec![
        PluginHotkeyBinding {
            plugin_id: "clipboard".to_string(),
            label: "Clipboard History".to_string(),
            trigger: "cb ".to_string(),
            shortcut: default_clipboard_shortcut().to_string(),
            enabled: true,
        },
        PluginHotkeyBinding {
            plugin_id: "snippets".to_string(),
            label: "Snippets".to_string(),
            trigger: "snip ".to_string(),
            shortcut: "Alt+Cmd+S".to_string(),
            enabled: false,
        },
        PluginHotkeyBinding {
            plugin_id: "ai".to_string(),
            label: "AI Chat".to_string(),
            trigger: "gpt ".to_string(),
            shortcut: "Alt+Cmd+G".to_string(),
            enabled: false,
        },
    ]
}

fn default_clipboard_shortcut() -> &'static str {
    if cfg!(target_os = "macos") {
        "Alt+Cmd+V"
    } else {
        "Ctrl+Shift+V"
    }
}

fn sanitize_bindings(bindings: Vec<PluginHotkeyBinding>) -> Vec<PluginHotkeyBinding> {
    let mut kept: Vec<PluginHotkeyBinding> = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let plugin_id = binding.plugin_id.trim().to_string();
        if plugin_id.is_empty() {
            continue;
        }
        let normalized = normalize_binding(binding, &plugin_id);
        if let Some(existing) = kept
            .iter_mut()
            .find(|candidate| candidate.plugin_id == plugin_id)
        {
            *existing = normalized;
        } else {
            kept.push(normalized);
        }
    }
    kept
}

fn normalize_binding(binding: PluginHotkeyBinding, plugin_id: &str) -> PluginHotkeyBinding {
    let trigger = if binding.trigger.trim().is_empty() {
        format!("{plugin_id} ")
    } else {
        format!("{} ", binding.trigger.trim())
    };
    let label = if binding.label.trim().is_empty() {
        plugin_id.to_string()
    } else {
        binding.label.trim().to_string()
    };
    PluginHotkeyBinding {
        plugin_id: plugin_id.to_string(),
        label,
        trigger,
        shortcut: binding.shortcut.trim().to_string(),
        enabled: binding.enabled,
    }
}

#[cfg(any(target_os = "macos", test))]
fn parse_focus_output(stdout: &str) -> SummonContext {
    let mut lines = stdout.lines();
    let frontmost_app = lines
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string);
    let role = lines.next().unwrap_or("").trim();
    SummonContext {
        focused_in_text_input: is_text_input_role(role),
        frontmost_app,
        ..SummonContext::default()
    }
}

#[cfg(target_os = "macos")]
async fn query_macos_focus() -> std::io::Result<SummonContext> {
    let script = r#"tell application "System Events"
  set frontProc to first application process whose frontmost is true
  set appName to name of frontProc
  set roleName to ""
  try
    set roleName to role of (value of attribute "AXFocusedUIElement" of frontProc)
  end try
  return appName & linefeed & roleName
end tell"#;

    let output = tokio::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        return Ok(SummonContext::default());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_focus_output(&stdout))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Duration;

    use crate::model::{ItemAction, ItemKind, PluginTriggerMeta, SearchItem};

    use super::{
        EXACT_TITLE_BOOST, HOTKEY_FILE, LATCH_BOOST, OPEN_HINT, PREFIX_TITLE_BOOST,
        PluginHotkeyStore, SummonContext, USAGE_BOOST_CAP, build_lazy_empty_state_items,
        default_clipboard_shortcut, detect_summon_context, is_text_input_role, parse_focus_output,
        rank_items_smart,
    };

    fn ranked_item(id: &str, title: &str, score: i64) -> SearchItem {
        SearchItem {
            id: id.to_string(),
            title: title.to_string(),
            subtitle: String::new(),
            kind: ItemKind::SystemCommand,
            icon_key: "test".to_string(),
            path: None,
            preview_text: None,
            badge: None,
            autocomplete: None,
            score,
            primary_action: ItemAction::CompleteQuery {
                query: String::new(),
            },
            secondary_actions: Vec::new(),

            control: None,
        }
    }

    fn plugin_meta(id: &str, name: &str, trigger: &str) -> PluginTriggerMeta {
        PluginTriggerMeta {
            plugin_id: id.to_string(),
            name: name.to_string(),
            trigger: trigger.to_string(),
            icon_key: format!("icon-{id}"),
            accent_hex: "#336699".to_string(),
            placeholder: "Search".to_string(),
            debounce_ms: 40,
        }
    }

    fn query_of(item: &SearchItem) -> &str {
        match &item.primary_action {
            ItemAction::CompleteQuery { query } => query,
            other => panic!("expected CompleteQuery, got {other:?}"),
        }
    }

    #[test]
    fn text_input_roles_cover_editable_controls_only() {
        for role in [
            "AXTextField",
            "AXTextArea",
            "AXComboBox",
            "AXSearchField",
            "AXSecureTextField",
            "AXTextView",
            "axtextfield",
            "text field",
            "Text Area",
            "combo box",
            "search field",
            "editable text",
            "text input",
        ] {
            assert!(is_text_input_role(role), "{role} should be editable text");
        }
        for role in [
            "",
            "AXStaticText",
            "AXButton",
            "AXWindow",
            "AXGroup",
            "AXWebArea",
            "AXList",
            "static text",
            "button",
        ] {
            assert!(
                !is_text_input_role(role),
                "{role} should not be editable text"
            );
        }
    }

    #[test]
    fn focus_probe_output_parses_app_and_role() {
        let focused = parse_focus_output("Notes\nAXTextField\n");
        assert!(focused.focused_in_text_input);
        assert_eq!(focused.frontmost_app.as_deref(), Some("Notes"));

        let window = parse_focus_output("Finder\nAXWindow\n");
        assert!(!window.focused_in_text_input);
        assert_eq!(window.frontmost_app.as_deref(), Some("Finder"));

        assert_eq!(parse_focus_output("   \n"), SummonContext::default());
        assert!(!parse_focus_output("Terminal\n").focused_in_text_input);
    }

    #[test]
    fn summon_context_deserializes_without_pin_path() {
        let ctx: SummonContext =
            serde_json::from_str(r#"{"focused_in_text_input":true,"frontmost_app":"Notes"}"#)
                .expect("legacy summon context");
        assert!(ctx.focused_in_text_input);
        assert_eq!(ctx.frontmost_app.as_deref(), Some("Notes"));
        assert!(ctx.pin_path.is_none());
        let encoded = serde_json::to_string(&SummonContext::default()).expect("encode");
        assert!(!encoded.contains("pin_path"));
    }

    #[tokio::test]
    async fn detect_summon_context_returns_within_bound() {
        let started = std::time::Instant::now();
        let ctx = detect_summon_context().await;
        assert!(started.elapsed() < Duration::from_secs(2));
        let _ = ctx.frontmost_app;
    }

    #[test]
    fn hotkey_store_seeds_persists_and_resolves_triggers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = PluginHotkeyStore::load_or_default(dir.path());
        assert!(!dir.path().join(HOTKEY_FILE).exists());

        let clipboard = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "clipboard")
            .expect("clipboard preset");
        assert_eq!(clipboard.trigger, "cb ");
        assert_eq!(clipboard.shortcut, default_clipboard_shortcut());
        assert!(clipboard.enabled);
        assert_eq!(clipboard.label, "Clipboard History");

        let snippets = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "snippets")
            .expect("snippets preset");
        assert_eq!(snippets.shortcut, "Alt+Cmd+S");
        assert_eq!(snippets.trigger, "snip ");
        assert!(!snippets.enabled);

        let ai = store
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "ai")
            .expect("ai preset");
        assert_eq!(ai.shortcut, "Alt+Cmd+G");
        assert!(!ai.enabled);

        assert_eq!(store.enabled_bindings().len(), 1);
        assert_eq!(store.enabled_bindings()[0].plugin_id, "clipboard");
        assert_eq!(store.trigger_for_hotkey_id("plugin:clipboard"), Some("cb "));
        assert_eq!(
            store.trigger_for_hotkey_id("plugin:snippets"),
            Some("snip ")
        );
        assert_eq!(store.trigger_for_hotkey_id("plugin:ai"), Some("gpt "));
        assert_eq!(store.trigger_for_hotkey_id("clipboard"), None);
        assert_eq!(store.trigger_for_hotkey_id("plugin:"), None);
        assert_eq!(store.trigger_for_hotkey_id("plugin:missing"), None);

        store
            .set_binding("clipboard", "Ctrl+Alt+V", false)
            .expect("update clipboard");
        store
            .set_binding("github", "Alt+Cmd+H", true)
            .expect("insert github");
        assert!(store.set_binding("  ", "Alt+Cmd+X", true).is_err());
        assert!(store.set_binding("github", "   ", true).is_err());

        let reloaded = PluginHotkeyStore::load_or_default(dir.path());
        let clipboard = reloaded
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "clipboard")
            .expect("persisted clipboard");
        assert_eq!(clipboard.shortcut, "Ctrl+Alt+V");
        assert!(!clipboard.enabled);
        let github = reloaded
            .bindings()
            .iter()
            .find(|binding| binding.plugin_id == "github")
            .expect("persisted github");
        assert_eq!(github.trigger, "github ");
        assert!(github.enabled);
        assert_eq!(
            reloaded.trigger_for_hotkey_id("plugin:github"),
            Some("github ")
        );
        assert!(
            reloaded
                .enabled_bindings()
                .iter()
                .any(|binding| binding.plugin_id == "github")
        );
        assert!(
            !reloaded
                .enabled_bindings()
                .iter()
                .any(|binding| binding.plugin_id == "clipboard")
        );
    }

    #[test]
    fn corrupt_hotkey_file_falls_back_to_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(HOTKEY_FILE), "{not json").expect("write");
        let store = PluginHotkeyStore::load_or_default(dir.path());
        assert_eq!(store.bindings().len(), 3);
        assert_eq!(store.trigger_for_hotkey_id("plugin:clipboard"), Some("cb "));
    }

    #[test]
    fn focused_text_input_puts_clipboard_then_snippets_first() {
        let ctx = SummonContext {
            focused_in_text_input: true,
            frontmost_app: Some("Notes".to_string()),
            ..SummonContext::default()
        };
        let triggers = vec![
            plugin_meta("github", "GitHub", "gh"),
            plugin_meta("clip-dup", "Clip Dup", "cb"),
        ];
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, true, true);

        assert_eq!(items[0].title, "Clipboard History");
        assert_eq!(items[0].score, 20_000);
        assert_eq!(items[0].badge.as_deref(), Some("→ Paste"));
        assert_eq!(items[0].autocomplete.as_deref(), Some("cb "));
        assert_eq!(query_of(&items[0]), "cb ");
        assert_eq!(items[0].kind, ItemKind::Clipboard);
        assert!(items[0].subtitle.contains(OPEN_HINT));

        assert_eq!(items[1].title, "Snippets");
        assert_eq!(items[1].score, 19_000);
        assert_eq!(items[1].badge.as_deref(), Some("→"));
        assert_eq!(query_of(&items[1]), "snip ");
        assert_eq!(items[1].autocomplete.as_deref(), Some("snip "));

        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert!(titles.iter().position(|title| *title == "AI Chat").unwrap() > 1);
        assert!(titles.contains(&"Web Search"));
        assert!(titles.contains(&"Browse Files"));
        assert!(titles.contains(&"GitHub"));
        assert!(!titles.contains(&"Clip Dup"));
        let github = items.iter().find(|item| item.title == "GitHub").unwrap();
        assert_eq!(query_of(github), "gh ");
        assert_eq!(github.autocomplete.as_deref(), Some("gh "));
        assert_eq!(github.icon_key, "icon-github");
        assert!(items.iter().all(|item| item.subtitle.contains(OPEN_HINT)));
        assert!(items.windows(2).all(|pair| pair[0].score >= pair[1].score));
    }

    #[test]
    fn unfocused_empty_state_ranks_core_triggers_then_plugins() {
        let ctx = SummonContext {
            focused_in_text_input: false,
            frontmost_app: Some("Finder".to_string()),
            ..SummonContext::default()
        };
        let triggers = vec![plugin_meta("github", "GitHub", "gh")];
        let items = build_lazy_empty_state_items(&ctx, &triggers, true, false, true);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec![
                "AI Chat",
                "Web Search",
                "Browse Files",
                "Clipboard History",
                "GitHub",
            ]
        );
        assert_eq!(query_of(&items[0]), "gpt ");
        assert_eq!(query_of(&items[1]), "gg ");
        assert!(items[1].subtitle.contains("gg / ddg"));
        assert_eq!(query_of(&items[2]), "~ ");
        assert_eq!(query_of(&items[3]), "cb ");
        assert_eq!(items[3].badge.as_deref(), Some("→"));
        assert_ne!(items[3].score, 20_000);
        assert!(items[3].score < items[2].score);
        assert_eq!(query_of(&items[4]), "gh ");
        assert!(items.iter().all(|item| item.score > 0));

        let without_clipboard = build_lazy_empty_state_items(&ctx, &triggers, false, true, true);
        let titles: Vec<_> = without_clipboard
            .iter()
            .map(|item| item.title.as_str())
            .collect();
        assert_eq!(
            titles,
            vec![
                "AI Chat",
                "Web Search",
                "Browse Files",
                "Snippets",
                "GitHub"
            ]
        );
        assert!(
            without_clipboard
                .iter()
                .all(|item| item.title != "Clipboard History")
        );
    }

    #[test]
    fn focused_without_clipboard_does_not_invent_a_paste_row() {
        let ctx = SummonContext {
            focused_in_text_input: true,
            frontmost_app: None,
            ..SummonContext::default()
        };
        let items = build_lazy_empty_state_items(&ctx, &[], false, true, true);
        assert_eq!(items[0].title, "Snippets");
        assert_eq!(items[0].score, 19_000);
        assert!(items.iter().all(|item| item.title != "Clipboard History"));
        assert!(
            items
                .iter()
                .all(|item| item.badge.as_deref() != Some("→ Paste"))
        );
    }

    #[test]
    fn disabled_files_omits_the_browse_files_row() {
        let ctx = SummonContext::default();
        let items = build_lazy_empty_state_items(&ctx, &[], true, true, false);
        let titles: Vec<_> = items.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["AI Chat", "Web Search", "Clipboard History", "Snippets"]
        );
        assert!(items.iter().all(|item| item.id != "empty:files"));
    }

    #[test]
    fn smart_rank_caps_usage_and_prefers_latch_then_exact_title() {
        let mut counts = HashMap::new();
        counts.insert("popular-prefix".to_string(), u32::MAX);
        counts.insert("popular-exact".to_string(), 10);

        let mut items = vec![
            ranked_item("popular-prefix", "Calendar Export", 50),
            ranked_item("popular-exact", "Notes", 50),
            ranked_item("exact", "Calendar", 50),
            ranked_item("latched", "zzzz latched", 50),
        ];
        rank_items_smart(&mut items, " calendar ", Some("latched"), &counts);

        assert_eq!(items[0].id, "latched");
        assert_eq!(items[0].score, 50 + LATCH_BOOST);
        assert_eq!(items[1].id, "exact");
        assert_eq!(items[1].score, 50 + EXACT_TITLE_BOOST);
        assert_eq!(items[2].id, "popular-prefix");
        let prefix_usage = items[2].score - 50 - PREFIX_TITLE_BOOST;
        assert_eq!(prefix_usage, USAGE_BOOST_CAP);
        let expected_ten = ((f64::from(10) + 1.0).ln() * 250.0) as i64;
        assert!(expected_ten < USAGE_BOOST_CAP);
        assert_eq!(
            items
                .iter()
                .find(|item| item.id == "popular-exact")
                .unwrap()
                .score,
            50 + expected_ten
        );
        assert!(items[1].score > items[2].score);
        assert!(items[0].score > items[1].score);
    }

    #[test]
    fn smart_rank_prefix_beats_history_and_ties_break_stably() {
        let mut counts = HashMap::new();
        counts.insert("old".to_string(), 100_000);
        let mut items = vec![
            ranked_item("old", "Something Else", 0),
            ranked_item("prefix", "Spark Notes", 0),
        ];
        rank_items_smart(&mut items, "spark", None, &counts);
        assert_eq!(items[0].id, "prefix");
        assert_eq!(items[0].score, PREFIX_TITLE_BOOST);
        assert_eq!(items[1].score, USAGE_BOOST_CAP);

        let mut tied = vec![
            ranked_item("1", "bb", 5),
            ranked_item("2", "aa", 5),
            ranked_item("3", "c", 5),
            ranked_item("4", "ddd", 5),
            ranked_item("5", "aa", 5),
        ];
        rank_items_smart(&mut tied, "", None, &HashMap::new());
        let order: Vec<_> = tied.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(order, vec!["3", "2", "5", "1", "4"]);
        assert!(tied.iter().all(|item| item.score == 5));
    }
}
