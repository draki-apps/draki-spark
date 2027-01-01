//! Adapter for components built against `draki:spark-plugin@0.1.0`.

use super::setup::truncate_chars;
use super::{StoreState, draki};

pub(super) mod guest {
    wasmtime::component::bindgen!({
        path: "wit-legacy",
        world: "spark-plugin",
        imports: { default: async | trappable },
    });
}

use guest::draki::spark_plugin::types as v1;

impl guest::draki::spark_plugin::types::Host for StoreState {}

impl guest::draki::spark_plugin::host::Host for StoreState {
    async fn is_canceled(&mut self) -> wasmtime::Result<bool> {
        Ok(self.cancel.is_cancelled() || self.scope_cancel.is_cancelled())
    }

    async fn http_fetch(
        &mut self,
        req: v1::HttpRequest,
    ) -> wasmtime::Result<Result<v1::HttpResponse, String>> {
        let response = self.perform_http(upgrade_request(req)).await;
        Ok(response.map(downgrade_response))
    }

    async fn kv_get(&mut self, key: String) -> wasmtime::Result<Option<String>> {
        Ok(self.host.kv_get(&self.plugin_id, &key))
    }

    async fn kv_set(&mut self, key: String, value: String) -> wasmtime::Result<Result<(), String>> {
        Ok(self.host.kv_set(&self.plugin_id, &key, &value))
    }

    async fn log(&mut self, level: String, message: String) -> wasmtime::Result<()> {
        let message = truncate_chars(&message, 2_000);
        eprintln!("spark-plugin[{}] {level}: {message}", self.plugin_id);
        Ok(())
    }
}

pub(super) fn upgrade_item(item: v1::ResultItem) -> draki::spark_plugin::types::ResultItem {
    draki::spark_plugin::types::ResultItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        icon_key: item.icon_key,
        badge: item.badge,
        path: item.path,
        preview_text: item.preview_text,
        autocomplete: item.autocomplete,
        score: item.score,
        primary_action: upgrade_action(item.primary_action),
        secondary_actions: item
            .secondary_actions
            .into_iter()
            .map(upgrade_action)
            .collect(),
        control: None,
    }
}

pub(super) fn upgrade_outcome(
    outcome: v1::ActionOutcome,
) -> draki::spark_plugin::types::ActionOutcome {
    draki::spark_plugin::types::ActionOutcome {
        close_launcher: outcome.close_launcher,
        toast: outcome.toast,
        copy_text: outcome.copy_text,
        open_url: outcome.open_url,
        replace_query: outcome.replace_query,
        refresh_results: false,
    }
}

fn upgrade_action(action: v1::ItemAction) -> draki::spark_plugin::types::ItemAction {
    draki::spark_plugin::types::ItemAction {
        id: action.id,
        label: action.label,
        shortcut_hint: action.shortcut_hint,
        icon_key: None,
        kind: upgrade_kind(action.kind),
        target: action.target,
        app_name: None,
    }
}

fn upgrade_kind(kind: v1::ActionKind) -> draki::spark_plugin::types::ActionKind {
    match kind {
        v1::ActionKind::OpenUrl => draki::spark_plugin::types::ActionKind::OpenUrl,
        v1::ActionKind::CopyText => draki::spark_plugin::types::ActionKind::CopyText,
        v1::ActionKind::CopyPath => draki::spark_plugin::types::ActionKind::CopyPath,
        v1::ActionKind::RevealInFinder => draki::spark_plugin::types::ActionKind::RevealInFinder,
        v1::ActionKind::OpenPath => draki::spark_plugin::types::ActionKind::OpenPath,
        v1::ActionKind::CompleteQuery => draki::spark_plugin::types::ActionKind::CompleteQuery,
        v1::ActionKind::PluginExecute => draki::spark_plugin::types::ActionKind::PluginExecute,
    }
}

fn upgrade_request(req: v1::HttpRequest) -> draki::spark_plugin::types::HttpRequest {
    draki::spark_plugin::types::HttpRequest {
        method: req.method,
        url: req.url,
        headers: req
            .headers
            .into_iter()
            .map(|header| draki::spark_plugin::types::HttpHeader {
                name: header.name,
                value: header.value,
            })
            .collect(),
        body: req.body,
        timeout_ms: req.timeout_ms,
    }
}

fn downgrade_response(response: draki::spark_plugin::types::HttpResponse) -> v1::HttpResponse {
    v1::HttpResponse {
        status: response.status,
        headers: response
            .headers
            .into_iter()
            .map(|header| v1::HttpHeader {
                name: header.name,
                value: header.value,
            })
            .collect(),
        body: response.body,
    }
}
