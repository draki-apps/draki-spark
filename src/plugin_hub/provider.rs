use super::*;

impl AsyncPluginProvider for PluginHub {
    fn static_triggers(&self) -> Vec<PluginTriggerMeta> {
        let mut triggers = Vec::new();
        let mut seen = HashSet::new();

        if let Some(host) = &self.wasm {
            for meta in host.static_triggers() {
                if seen.insert(meta.trigger.to_ascii_lowercase()) {
                    triggers.push(meta);
                }
            }
        }

        for meta in self.builtin_plugins().static_triggers() {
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

            let mut tasks = JoinSet::new();
            let builtins = self.builtin_plugins();
            let builtin_ctx = ctx.clone();
            let builtin_cancel = cancel.clone();
            tasks.spawn(async move {
                tokio::select! {
                    biased;
                    _ = builtin_cancel.cancelled() => Vec::new(),
                    items = builtins.query(builtin_ctx, builtin_cancel.clone()) => items,
                }
            });

            if let Some(wasm) = &self.wasm {
                let wasm = Arc::clone(wasm);
                let wasm_ctx = ctx.clone();
                let wasm_cancel = cancel.clone();
                tasks.spawn(async move {
                    tokio::select! {
                        biased;
                        _ = wasm_cancel.cancelled() => Vec::new(),
                        items = wasm.query(wasm_ctx, wasm_cancel.clone()) => items,
                    }
                });
            }

            let mut items = Vec::new();
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        tasks.abort_all();
                        return Vec::new();
                    }
                    joined = tasks.join_next() => {
                        match joined {
                            Some(Ok(batch)) => items.extend(batch),
                            Some(Err(_)) => {}
                            None => break,
                        }
                    }
                }
            }
            items
        })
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
            if self.owns_builtin(&plugin_id) {
                return self
                    .builtin_plugins()
                    .execute(&plugin_id, &action_id, &payload, cancel)
                    .await;
            }
            if let Some(wasm) = &self.wasm {
                return wasm.execute(&plugin_id, &action_id, &payload, cancel).await;
            }
            anyhow::bail!("unknown plugin `{plugin_id}`")
        })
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
