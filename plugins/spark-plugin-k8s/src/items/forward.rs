use spark_plugin_guest::{ActionKind, ResultItem, Scorer, item_action};

use super::guides::no_match_item;
use super::rows::{plugin_item, sort_items};
use crate::model::{ForwardTarget, K8sQuery, PodRecord, PortMapping, ROW_SCORE, ServiceRecord};
use crate::parse::{default_port_mapping, is_safe_k8s_token};

pub(crate) fn collect_forward_targets(
    services: &[ServiceRecord],
    pods: &[PodRecord],
    explicit: Option<PortMapping>,
) -> Vec<ForwardTarget> {
    let mut targets = Vec::new();
    for service in services {
        push_service_targets(&mut targets, service, explicit);
    }
    for pod in pods {
        if pod.status == "Running" {
            push_pod_targets(&mut targets, pod, explicit);
        }
    }
    targets
}

fn push_service_targets(
    targets: &mut Vec<ForwardTarget>,
    service: &ServiceRecord,
    explicit: Option<PortMapping>,
) {
    if !is_safe_k8s_token(&service.name) {
        return;
    }
    push_named(
        targets,
        "svc",
        &service.name,
        &service.namespace,
        &service.ports,
        explicit,
    );
}

fn push_pod_targets(
    targets: &mut Vec<ForwardTarget>,
    pod: &PodRecord,
    explicit: Option<PortMapping>,
) {
    if !is_safe_k8s_token(&pod.name) {
        return;
    }
    push_named(
        targets,
        "pod",
        &pod.name,
        &pod.namespace,
        &pod.ports,
        explicit,
    );
}

fn push_named(
    targets: &mut Vec<ForwardTarget>,
    kind: &'static str,
    name: &str,
    namespace: &str,
    ports: &[u16],
    explicit: Option<PortMapping>,
) {
    if let Some(mapping) = explicit {
        targets.push(ForwardTarget {
            kind,
            name: name.to_owned(),
            namespace: namespace.to_owned(),
            mapping,
        });
        return;
    }
    for remote in ports {
        targets.push(ForwardTarget {
            kind,
            name: name.to_owned(),
            namespace: namespace.to_owned(),
            mapping: default_port_mapping(*remote),
        });
    }
}

pub(crate) fn items_from_forward_targets(
    targets: &[ForwardTarget],
    filter: &str,
) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
    let mut items = Vec::new();
    for target in targets {
        let mapping_text = format!("{}:{}", target.mapping.local, target.mapping.remote);
        let title = forward_title(target);
        let Some(score) = scorer.score(&[
            target.name.as_str(),
            target.namespace.as_str(),
            target.kind,
            mapping_text.as_str(),
            title.as_str(),
        ]) else {
            continue;
        };
        items.push(forward_item(target, &title, score + ROW_SCORE));
    }
    items
}

fn forward_item(target: &ForwardTarget, title: &str, score: i64) -> ResultItem {
    let target_ref = format!("{}/{}", target.kind, target.name);
    let command = forward_command(target);
    let url = forward_url(target.mapping.local);
    let payload = serde_json::json!({
        "target": target_ref,
        "local": target.mapping.local,
        "remote": target.mapping.remote,
    })
    .to_string();
    let primary = if is_safe_k8s_token(&target_ref) {
        item_action(
            "port-forward",
            "Port Forward",
            "↩",
            ActionKind::PluginExecute,
            payload,
        )
    } else {
        item_action(
            "copy-pf-name",
            "Copy Name",
            "",
            ActionKind::CopyText,
            target.name.clone(),
        )
    };
    plugin_item(
        format!(
            "k8s:pf:{}:{}:{}:{}:{}",
            target.kind, target.namespace, target.name, target.mapping.local, target.mapping.remote
        ),
        title,
        forward_subtitle(target),
        Some(format!("`{command}`")),
        None,
        score,
        primary,
        vec![
            item_action(
                "copy-pf",
                "Copy Port-Forward Command",
                "⌘C",
                ActionKind::CopyText,
                command,
            ),
            item_action(
                "open-pf",
                format!("Open {url}"),
                "⌘O",
                ActionKind::OpenUrl,
                url,
            ),
            super::guides::refresh_action(),
        ],
    )
}

pub(crate) fn forward_title(target: &ForwardTarget) -> String {
    format!(
        "{}/{} · {}:{}",
        target.kind, target.name, target.mapping.local, target.mapping.remote
    )
}

fn forward_subtitle(target: &ForwardTarget) -> String {
    let kind = if target.kind == "svc" {
        "Service"
    } else {
        "Pod"
    };
    if target.namespace.is_empty() {
        kind.to_owned()
    } else {
        format!("{kind} · {}", target.namespace)
    }
}

pub(crate) fn forward_command(target: &ForwardTarget) -> String {
    format!(
        "kubectl port-forward {}/{} {}:{}",
        target.kind, target.name, target.mapping.local, target.mapping.remote
    )
}

pub(crate) fn forward_url(local: u16) -> String {
    format!("http://127.0.0.1:{local}")
}

pub(crate) fn forward_empty_hint(query: &K8sQuery, nothing_exposed: bool) -> ResultItem {
    if nothing_exposed && query.filter.is_empty() && query.port_mapping.is_none() {
        no_match_item(
            "k8s:hint:pf-empty",
            "No exposed ports",
            "Try k8s pf <name> 8080:80",
        )
    } else if query.filter.is_empty() {
        no_match_item(
            "k8s:hint:pf-filter",
            "No matching services or pods",
            "Nothing matched that port-forward",
        )
    } else {
        no_match_item(
            "k8s:hint:pf-filter",
            "No matching services or pods",
            &query.filter,
        )
    }
}

pub(crate) fn finish_forward_items(mut items: Vec<ResultItem>) -> Vec<ResultItem> {
    sort_items(&mut items);
    items
}
