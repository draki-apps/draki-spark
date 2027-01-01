use std::sync::Arc;

use spark_core::{PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;
use wasmtime::Engine;
use wasmtime::component::Component;

use super::legacy::{self, guest as legacy_guest};
use super::mapping::{map_outcome, map_result};
use super::setup::wt;
use super::store::open_store;
use super::{HostInner, PluginEntry, SparkPlugin, draki};

pub(super) fn imports_v2(engine: &Engine, component: &Component) -> bool {
    component
        .component_type()
        .get_import(engine, "draki:spark-plugin/host@0.2.0")
        .is_some()
}

pub(super) async fn run_query_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<SearchItem>> {
    if imports_v2(&inner.engine, component) {
        query_v2(inner, entry, component, ctx, cancel).await
    } else {
        query_v1(inner, entry, component, ctx, cancel).await
    }
}

pub(super) async fn run_execute_call(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    if imports_v2(&inner.engine, component) {
        execute_v2(inner, entry, component, action_id, payload, cancel).await
    } else {
        execute_v1(inner, entry, component, action_id, payload, cancel).await
    }
}

async fn query_v2(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<SearchItem>> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(SparkPlugin::instantiate_async(&mut store, component, &inner.linker).await)?;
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

async fn execute_v2(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let mut store = open_store(inner, entry, cancel);
    let instance = wt(SparkPlugin::instantiate_async(&mut store, component, &inner.linker).await)?;
    let (output,) = wt(instance
        .func_execute()
        .call_async(&mut store, (action_id, payload))
        .await)?;
    output.map(map_outcome).map_err(anyhow::Error::msg)
}

async fn query_v1(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    ctx: &QueryContext,
    cancel: &CancellationToken,
) -> anyhow::Result<Vec<SearchItem>> {
    let mut store = open_store(inner, entry, cancel);
    let instance =
        wt(
            legacy_guest::SparkPlugin::instantiate_async(&mut store, component, &inner.linker)
                .await,
        )?;
    let input = legacy_input(ctx);
    let (output,) = wt(instance
        .func_query()
        .call_async(&mut store, (&input,))
        .await)?;
    let items = output.map_err(anyhow::Error::msg)?;
    let plugin_id = entry.record.manifest.id.as_str();
    Ok(items
        .into_iter()
        .map(legacy::upgrade_item)
        .map(|item| map_result(plugin_id, item))
        .collect())
}

async fn execute_v1(
    inner: &Arc<HostInner>,
    entry: &PluginEntry,
    component: &Component,
    action_id: &str,
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let mut store = open_store(inner, entry, cancel);
    let instance =
        wt(
            legacy_guest::SparkPlugin::instantiate_async(&mut store, component, &inner.linker)
                .await,
        )?;
    let (output,) = wt(instance
        .func_execute()
        .call_async(&mut store, (action_id, payload))
        .await)?;
    output
        .map(legacy::upgrade_outcome)
        .map(map_outcome)
        .map_err(anyhow::Error::msg)
}

pub(super) fn query_input(ctx: &QueryContext) -> draki::spark_plugin::types::QueryInput {
    draki::spark_plugin::types::QueryInput {
        raw_query: ctx.raw_query.clone(),
        trigger: ctx.trigger.clone(),
        terms: ctx.terms.clone(),
        limit: u32::try_from(ctx.limit).unwrap_or(u32::MAX),
    }
}

fn legacy_input(ctx: &QueryContext) -> legacy_guest::draki::spark_plugin::types::QueryInput {
    legacy_guest::draki::spark_plugin::types::QueryInput {
        raw_query: ctx.raw_query.clone(),
        trigger: ctx.trigger.clone(),
        terms: ctx.terms.clone(),
        limit: u32::try_from(ctx.limit).unwrap_or(u32::MAX),
    }
}
