use std::sync::Arc;

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use super::cache::CompiledPlugin;
use super::mapping::{map_outcome, map_result};
use super::setup::wt;
use super::store::open_store;
use super::{HostInner, PluginEntry, draki};

pub(super) async fn run_query_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    compiled: &CompiledPlugin,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<SearchItem>> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(compiled.pre.instantiate_async(&mut store).await)?;
    let input = query_input(ctx);
    let (output,) = wt(instance
        .func_query()
        .call_async(&mut store, (&input,))
        .await)?;
    let items = output.map_err(anyhow::Error::msg)?;
    let plugin_id = entry.record.manifest.id.as_str();
    Ok(items
        .into_iter()
        .map(|item| map_result(plugin_id, item))
        .collect())
}

pub(super) async fn run_execute_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    compiled: &CompiledPlugin,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(compiled.pre.instantiate_async(&mut store).await)?;
    let (output,) = wt(instance
        .func_execute()
        .call_async(&mut store, (action_id, payload))
        .await)?;
    output.map(map_outcome).map_err(anyhow::Error::msg)
}

pub(super) fn query_input(ctx: &QueryContext) -> draki::spark_plugin::types::QueryInput {
    draki::spark_plugin::types::QueryInput {
        raw_query: ctx.raw_query.clone(),
        trigger: ctx.trigger.clone(),
        terms: ctx.terms.clone(),
        limit: u32::try_from(ctx.limit).unwrap_or(u32::MAX),
    }
}
