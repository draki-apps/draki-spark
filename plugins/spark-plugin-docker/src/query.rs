//! Query routing for container and image listings.

use spark_plugin_guest::{HostApi, QueryInput, ResultItem};

use crate::guide::{daemon_guide, missing_cli_item, start_failed_item};
use crate::host_exec::{container_list_args, detect_cli, image_list_args, run_listing};
use crate::items::{container_items, image_items};
use crate::model::{DockerView, matches_global_query, query_from_context};
use crate::parse::{parse_container_listing, parse_image_listing};

pub(crate) fn run_query(host: &impl HostApi, input: &QueryInput) -> Vec<ResultItem> {
    if host.is_canceled() {
        return Vec::new();
    }
    let triggered = input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty());
    let text = if input.terms.trim().is_empty() {
        input.raw_query.trim()
    } else {
        input.terms.trim()
    };
    if !triggered && !matches_global_query(text) {
        return Vec::new();
    }
    let parsed = query_from_context(input.trigger.as_deref(), &input.terms, &input.raw_query);
    let Some(cli) = detect_cli(host) else {
        return vec![missing_cli_item()];
    };
    if host.is_canceled() {
        return Vec::new();
    }
    let args = match parsed.view {
        DockerView::Containers => container_list_args(),
        DockerView::Images => image_list_args(),
    };
    let output = match run_listing(host, cli, args) {
        Ok(output) => output,
        Err(err) => {
            if host.is_canceled() || err.contains("cancelled") || err.contains("canceled") {
                return Vec::new();
            }
            return vec![start_failed_item(cli, &err)];
        }
    };
    if host.is_canceled() {
        return Vec::new();
    }
    if !output.ok {
        return vec![daemon_guide(cli, &output.stderr)];
    }
    match parsed.view {
        DockerView::Containers => container_items(
            &parse_container_listing(&output.stdout),
            &parsed.filter,
            cli,
        ),
        DockerView::Images => {
            image_items(&parse_image_listing(&output.stdout), &parsed.filter, cli)
        }
    }
}
