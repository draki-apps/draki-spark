use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost,
};

use super::model::{Action, ActionKind as CoreActionKind, Item, Outcome, PluginHost, QueryRequest};
use super::query::{handle_execute, handle_query, plugin_metadata};

struct Component;

impl SparkGuestPlugin for Component {
    fn info() -> PluginInfo {
        let meta = plugin_metadata();
        PluginInfo {
            id: meta.id.to_string(),
            name: meta.name.to_string(),
            version: meta.version.to_string(),
            description: meta.description.to_string(),
            default_trigger: meta.default_trigger.to_string(),
            icon_key: meta.icon_key.to_string(),
            accent_hex: meta.accent_hex.to_string(),
            placeholder: meta.placeholder.to_string(),
        }
    }

    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        let request = QueryRequest {
            raw_query: input.raw_query,
            trigger: input.trigger,
            terms: input.terms,
            limit: input.limit,
        };
        let items = handle_query(&request, &GuestHost)?;
        Ok(items.into_iter().map(map_item).collect())
    }

    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        let outcome = handle_execute(&action_id, &payload, &GuestHost)?;
        Ok(map_outcome(outcome))
    }
}

struct GuestHost;

impl PluginHost for GuestHost {
    fn is_canceled(&self) -> bool {
        HostApi::is_canceled(&WasmHost)
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        HostApi::kv_get(&WasmHost, key)
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        HostApi::kv_set(&WasmHost, key, value)
    }
}

fn map_item(item: Item) -> ResultItem {
    ResultItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        icon_key: item.icon_key,
        badge: item.badge,
        path: item.path,
        preview_text: item.preview_text,
        autocomplete: item.autocomplete,
        score: item.score,
        primary_action: map_action(item.primary_action),
        secondary_actions: item.secondary_actions.into_iter().map(map_action).collect(),
        control: None,
    }
}

fn map_action(action: Action) -> ItemAction {
    ItemAction {
        id: action.id,
        label: action.label,
        shortcut_hint: action.shortcut_hint,
        icon_key: None,
        kind: match action.kind {
            CoreActionKind::OpenUrl => ActionKind::OpenUrl,
            CoreActionKind::CopyText => ActionKind::CopyText,
            CoreActionKind::PluginExecute => ActionKind::PluginExecute,
        },
        target: action.target,
        app_name: None,
    }
}

fn map_outcome(outcome: Outcome) -> ActionOutcome {
    ActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url,
        replace_query: outcome.replace_query,
        refresh_results: false,
    }
}

spark_plugin_guest::export_spark_plugin!(Component);
