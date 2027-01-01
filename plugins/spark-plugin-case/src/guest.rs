use super::items::{CaseAction, CaseItem, run_execute, run_query};

wit_bindgen::generate!({
    path: "wit",
    world: "spark-plugin",
});

use draki::spark_plugin::host;
use draki::spark_plugin::types::{ActionKind, ItemAction};

struct CasePlugin;

fn to_action(action: CaseAction) -> ItemAction {
    match action {
        CaseAction::CopyText { text } => ItemAction {
            id: "copy".into(),
            label: "Copy".into(),
            shortcut_hint: "↩".into(),
            kind: ActionKind::CopyText,
            target: text,
        },
        CaseAction::CompleteQuery { query } => ItemAction {
            id: "complete".into(),
            label: "Complete".into(),
            shortcut_hint: "Tab".into(),
            kind: ActionKind::CompleteQuery,
            target: query,
        },
    }
}

fn to_item(item: CaseItem) -> ResultItem {
    ResultItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        icon_key: item.icon_key,
        badge: item.badge,
        path: None,
        preview_text: item.preview_text,
        autocomplete: None,
        score: item.score,
        primary_action: to_action(item.primary_action),
        secondary_actions: Vec::new(),
    }
}

impl Guest for CasePlugin {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "case-converter".into(),
            name: "Case Converter".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Convert text between identifier case styles".into(),
            default_trigger: "case".into(),
            icon_key: "code".into(),
            accent_hex: "#06B6D4".into(),
            placeholder: "Type text to convert case (e.g. helloWorld)".into(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        let trigger = input.trigger.as_deref().unwrap_or("case");
        Ok(run_query(Some(trigger), &input.terms, host::is_canceled())
            .into_iter()
            .map(to_item)
            .collect())
    }

    fn execute(action_id: String, _payload: String) -> Result<ActionOutcome, String> {
        Err(run_execute(&action_id, host::is_canceled()).unwrap_err())
    }
}

export!(CasePlugin);
