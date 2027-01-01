use std::collections::{HashMap, HashSet};

use super::*;

impl AsyncPluginProvider for PluginHub {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let Some(host) = &self.wasm else {
            return Vec::new();
        };
        let mut triggers = Vec::new();
        let mut seen = HashSet::new();
        for meta in host.static_triggers() {
            if seen.insert(meta.trigger.to_ascii_lowercase()) {
                triggers.push(meta);
            }
        }
        triggers
    }

    fn query<'a>(
        &'a self,
        ctx: QueryContext,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = Vec<SearchItem>> + Send + 'a>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Vec::new();
            }
            let Some(wasm) = &self.wasm else {
                return Vec::new();
            };
            let wasm = Arc::clone(wasm);
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Vec::new(),
                items = wasm.query(ctx, cancel.clone()) => items,
            }
        })
    }

    fn required_os_permissions(&self, trigger: &str) -> Option<(String, String, Vec<String>)> {
        self.wasm.as_ref()?.required_os_permissions(trigger)
    }

    fn execute<'a>(
        &'a self,
        plugin_id: &'a str,
        action_id: &'a str,
        payload: &'a str,
        cancel: CancellationToken,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>> {
        let plugin_id = plugin_id.to_string();
        let action_id = action_id.to_string();
        let payload = payload.to_string();
        Box::pin(async move {
            if cancel.is_cancelled() {
                anyhow::bail!("cancelled");
            }
            let Some(wasm) = &self.wasm else {
                anyhow::bail!("unknown plugin `{plugin_id}`");
            };
            wasm.execute(&plugin_id, &action_id, &payload, cancel).await
        })
    }
}

impl PluginHub {
    pub fn os_permission_consumers(&self) -> HashMap<String, Vec<String>> {
        self.wasm
            .as_ref()
            .map(|host| host.os_permission_consumers())
            .unwrap_or_default()
    }
}

impl AsyncClose for PluginHub {
    fn close(&self) -> impl Future<Output = ()> + Send {
        let wasm = self.wasm.clone();
        async move {
            if let Some(host) = wasm {
                host.close().await;
            }
        }
    }
}
