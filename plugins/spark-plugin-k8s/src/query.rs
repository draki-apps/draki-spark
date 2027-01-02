use spark_plugin_guest::{HostApi, QueryInput};

use crate::actions::{get_json_args, kubectl_stdout, namespace_args};
use crate::cache::{
    read_cached_namespaces, read_cached_pods, read_cached_services, write_cached_namespaces,
    write_cached_pods, write_cached_services,
};
use crate::items::{
    ResultItem, collect_forward_targets, context_view, finish_forward, forward_empty_hint,
    items_from_forward_targets, items_from_namespaces, items_from_pods, json_guide, limit_items,
    missing_config_item, with_overview,
};
use crate::model::{Fetch, K8sView, KubeSnapshot, PodRecord, ServiceRecord};
use crate::parse::{
    matches_global_query, parse_k8s_query, parse_namespace_lines, parse_pod_list,
    parse_service_list,
};
use crate::snapshot::load_snapshot;

pub(crate) fn run_query(host: &impl HostApi, input: QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let text = search_text(&input);
    if !is_triggered(&input) && !matches_global_query(&text) {
        return Ok(Vec::new());
    }
    let parsed = parse_k8s_query(&text);
    let Some(snapshot) = load_snapshot(host)? else {
        return Ok(Vec::new());
    };
    if !snapshot.found {
        return Ok(limit_items(
            vec![missing_config_item(&snapshot.display_path)],
            input.limit,
        ));
    }
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let items = match parsed.view {
        K8sView::Contexts => context_view(&snapshot, &parsed.filter),
        K8sView::Namespaces => namespace_view(host, &snapshot, &parsed.filter),
        K8sView::PortForward => port_forward_view(host, &snapshot, &parsed),
        K8sView::Pods => pod_view(host, &snapshot, &parsed),
    };
    if host.is_canceled() {
        Ok(Vec::new())
    } else {
        Ok(limit_items(items, input.limit))
    }
}

fn is_triggered(input: &QueryInput) -> bool {
    input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty())
}

fn search_text(input: &QueryInput) -> String {
    let terms = input.terms.trim();
    if input
        .trigger
        .as_deref()
        .is_some_and(|trigger| !trigger.trim().is_empty())
    {
        return terms.to_owned();
    }
    if terms.is_empty() {
        input.raw_query.trim().to_owned()
    } else {
        terms.to_owned()
    }
}

fn namespace_view(host: &impl HostApi, snapshot: &KubeSnapshot, filter: &str) -> Vec<ResultItem> {
    let current = snapshot.active_namespace();
    let ctx = snapshot.current_context.as_str();
    if let Some(cached) = read_cached_namespaces(host, ctx) {
        return render_namespaces(&cached, &current, filter);
    }
    match kubectl_stdout(host, namespace_args()) {
        Fetch::Cancelled => Vec::new(),
        Fetch::Guide(item) => vec![item],
        Fetch::Ready(stdout) => {
            let names = parse_namespace_lines(&stdout);
            if !names.is_empty() {
                write_cached_namespaces(host, ctx, &names);
            }
            render_namespaces(&names, &current, filter)
        }
    }
}

fn render_namespaces(names: &[String], current: &str, filter: &str) -> Vec<ResultItem> {
    if names.is_empty() {
        vec![crate::items::guide_item(
            "k8s:guide:no-namespaces",
            "No namespaces found",
            "The cluster returned an empty namespace list",
            spark_plugin_guest::item_action(
                "copy-get-ns",
                "Copy command",
                "",
                spark_plugin_guest::ActionKind::CopyText,
                "kubectl get namespaces",
            ),
        )]
    } else {
        items_from_namespaces(names, current, filter)
    }
}

fn pod_view(
    host: &impl HostApi,
    snapshot: &KubeSnapshot,
    query: &crate::model::K8sQuery,
) -> Vec<ResultItem> {
    let namespace = snapshot.active_namespace();
    let ctx = snapshot.current_context.as_str();
    if let Some(pods) = read_cached_pods(host, ctx, &namespace) {
        return items_from_pods(snapshot, &pods, &query.filter, query.overview);
    }
    match kubectl_stdout(host, get_json_args("pods", Some(namespace.as_str()))) {
        Fetch::Cancelled => Vec::new(),
        Fetch::Guide(item) => with_overview(snapshot, query.overview, item),
        Fetch::Ready(stdout) => match parse_pod_list(&stdout) {
            Ok(pods) => {
                write_cached_pods(host, ctx, &namespace, &pods);
                items_from_pods(snapshot, &pods, &query.filter, query.overview)
            }
            Err(_) => with_overview(snapshot, query.overview, json_guide("pods")),
        },
    }
}

fn port_forward_view(
    host: &impl HostApi,
    snapshot: &KubeSnapshot,
    query: &crate::model::K8sQuery,
) -> Vec<ResultItem> {
    let namespace = snapshot.active_namespace();
    let ctx = snapshot.current_context.as_str();
    let mut guides = Vec::new();
    let mut canceled = false;

    let service_rows: Vec<ServiceRecord> =
        if let Some(cached) = read_cached_services(host, ctx, &namespace) {
            cached
        } else {
            let fetch = kubectl_stdout(host, get_json_args("svc", Some(namespace.as_str())));
            if matches!(fetch, Fetch::Cancelled) {
                canceled = true;
                Vec::new()
            } else {
                let rows = take_parsed(fetch, &mut guides, "svc", parse_service_list);
                if guides.is_empty() {
                    write_cached_services(host, ctx, &namespace, &rows);
                }
                rows
            }
        };

    let pod_rows: Vec<PodRecord> = if canceled {
        return Vec::new();
    } else if let Some(cached) = read_cached_pods(host, ctx, &namespace) {
        cached
    } else {
        let fetch = kubectl_stdout(host, get_json_args("pods", Some(namespace.as_str())));
        if matches!(fetch, Fetch::Cancelled) {
            return Vec::new();
        }
        let prev_guides = guides.len();
        let rows = take_parsed(fetch, &mut guides, "pods", parse_pod_list);
        if guides.len() == prev_guides {
            write_cached_pods(host, ctx, &namespace, &rows);
        }
        rows
    };

    if service_rows.is_empty() && pod_rows.is_empty() && !guides.is_empty() {
        return guides.into_iter().take(1).collect();
    }
    let targets = collect_forward_targets(&service_rows, &pod_rows, query.port_mapping);
    let mut items = items_from_forward_targets(&targets, &query.filter);
    if items.is_empty() {
        items.push(forward_empty_hint(query, targets.is_empty()));
    }
    if let Some(guide) = guides.into_iter().next() {
        items.push(guide);
    }
    finish_forward(items)
}

fn take_parsed<T>(
    fetch: Fetch<String>,
    guides: &mut Vec<ResultItem>,
    kind: &str,
    parse: impl FnOnce(&str) -> Result<Vec<T>, String>,
) -> Vec<T> {
    match fetch {
        Fetch::Ready(stdout) => match parse(&stdout) {
            Ok(rows) => rows,
            Err(_) => {
                guides.push(json_guide(kind));
                Vec::new()
            }
        },
        Fetch::Guide(item) => {
            guides.push(item);
            Vec::new()
        }
        Fetch::Cancelled => Vec::new(),
    }
}
