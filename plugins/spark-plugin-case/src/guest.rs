use spark_plugin_guest::{
    ActionKind, HostApi, PluginInfo, QueryInput, ResultItem, SparkGuestPlugin, WasmHost,
    item_action,
};

use super::items::{CaseAction, CaseItem, run_execute, run_query};

struct CasePlugin;

fn to_action(action: CaseAction) -> spark_plugin_guest::ItemAction {
    match action {
        CaseAction::CopyText { text } => {
            item_action("copy", "Copy", "↩", ActionKind::CopyText, text)
        }
        CaseAction::CompleteQuery { query } => item_action(
            "complete",
            "Complete",
            "Tab",
            ActionKind::CompleteQuery,
            query,
        ),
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
        control: None,
    }
}

impl SparkGuestPlugin for CasePlugin {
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
        query_with(&WasmHost, input)
    }

    fn execute(
        action_id: String,
        _payload: String,
    ) -> Result<spark_plugin_guest::ActionOutcome, String> {
        execute_with(&WasmHost, &action_id)
    }
}

fn query_with(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    let trigger = input.trigger.as_deref().unwrap_or("case");
    Ok(run_query(Some(trigger), &input.terms, host.is_canceled())
        .into_iter()
        .map(to_item)
        .collect())
}

fn execute_with(
    host: &impl HostApi,
    action_id: &str,
) -> Result<spark_plugin_guest::ActionOutcome, String> {
    Err(run_execute(action_id, host.is_canceled()).unwrap_err())
}

spark_plugin_guest::export_spark_plugin!(CasePlugin);
