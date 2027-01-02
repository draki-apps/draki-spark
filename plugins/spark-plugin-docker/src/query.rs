//! Query routing for container and image listings with short-TTL KV caching.

use spark_plugin_guest::{HostApi, QueryInput, ResultItem};

use crate::cache::{read_cached_listing, write_cached_listing};
use crate::guide::{daemon_guide, missing_cli_item, start_failed_item};
use crate::host_exec::{
    CLI_CANDIDATES, CommandOutput, container_list_args, image_list_args, installed_clis,
    run_listing,
};
use crate::items::{container_items, image_items, limit_items};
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

    if let Some(cached) = read_cached_listing(host, parsed.view) {
        return render_listing(
            parsed.view,
            &cached.stdout,
            &parsed.filter,
            cached.cli,
            input.limit,
        );
    }

    let Some((cli, output)) = fetch_live_listing(host, parsed.view) else {
        if host.is_canceled() {
            return Vec::new();
        }
        return vec![missing_cli_item()];
    };
    if host.is_canceled() {
        return Vec::new();
    }
    match output {
        Ok(output) if output.ok => {
            write_cached_listing(host, parsed.view, cli, &output.stdout);
            render_listing(
                parsed.view,
                &output.stdout,
                &parsed.filter,
                cli,
                input.limit,
            )
        }
        Ok(output) => vec![daemon_guide(cli, &output.stderr)],
        Err(err) => {
            let lowered = err.to_ascii_lowercase();
            if host.is_canceled() || lowered.contains("cancelled") || lowered.contains("canceled") {
                Vec::new()
            } else {
                vec![start_failed_item(cli, &err)]
            }
        }
    }
}

fn fetch_live_listing(
    host: &impl HostApi,
    view: DockerView,
) -> Option<(&'static str, Result<CommandOutput, String>)> {
    let args = match view {
        DockerView::Containers => container_list_args,
        DockerView::Images => image_list_args,
    };
    // First prefer an engine whose `version` handshake is live (`docker`, then `podman`).
    for candidate in CLI_CANDIDATES {
        if host.is_canceled() {
            return None;
        }
        let version = host.exec_command(&crate::host_exec::request(
            candidate,
            vec!["version".to_owned()],
            crate::model::LIST_TIMEOUT_MS,
        ));
        if version.is_ok_and(|res| res.exit_code == 0) {
            return Some((candidate, run_listing(host, candidate, args())));
        }
    }
    // If no daemon answered `version`, check if a CLI binary is installed via `--version`
    // so we surface an actionable "daemon is not running" guide instead of "CLI not found".
    let installed = installed_clis(host);
    let primary = installed.first().copied()?;
    Some((primary, run_listing(host, primary, args())))
}

fn render_listing(
    view: DockerView,
    stdout: &str,
    filter: &str,
    cli: &str,
    limit: u32,
) -> Vec<ResultItem> {
    let items = match view {
        DockerView::Containers => container_items(&parse_container_listing(stdout), filter, cli),
        DockerView::Images => image_items(&parse_image_listing(stdout), filter, cli),
    };
    limit_items(items, limit)
}
