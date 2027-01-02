use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, Scorer, item_action};

use super::rows::plugin_item;
use crate::model::{PodRecord, ROW_SCORE};
use crate::parse::is_safe_k8s_token;

pub(crate) fn pod_row_items(pods: &[PodRecord], filter: &str) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
    let mut items = Vec::new();
    for pod in pods {
        let Some(score) = scorer.score(&[
            pod.name.as_str(),
            pod.status.as_str(),
            pod.ready.as_str(),
            pod.ip.as_str(),
            pod.namespace.as_str(),
        ]) else {
            continue;
        };
        let payload = serde_json::json!({ "pod": pod.name }).to_string();
        let primary = if is_safe_k8s_token(&pod.name) {
            item_action("exec", "Exec", "↩", ActionKind::PluginExecute, payload)
        } else {
            item_action(
                "copy-pod",
                "Copy Pod Name",
                "",
                ActionKind::CopyText,
                pod.name.clone(),
            )
        };
        items.push(plugin_item(
            format!("k8s:pod:{}:{}", pod.namespace, pod.name),
            pod.name.clone(),
            pod_subtitle(pod),
            Some(pod_preview(pod)),
            Some(pod.status.clone()),
            score + ROW_SCORE,
            primary,
            pod_secondary(pod),
        ));
    }
    items
}

fn pod_subtitle(pod: &PodRecord) -> String {
    let ip = if pod.ip.is_empty() {
        "no IP"
    } else {
        pod.ip.as_str()
    };
    format!(
        "{} · {} · {} restarts · {ip}",
        pod.status, pod.ready, pod.restarts
    )
}

fn pod_preview(pod: &PodRecord) -> String {
    let ip = if pod.ip.is_empty() {
        "—"
    } else {
        pod.ip.as_str()
    };
    let mut text = format!(
        "**{}**\n\n- Status: {}\n- Ready: {}\n- Restarts: {}\n- Pod IP: {ip}\n- Namespace: {}",
        pod.name, pod.status, pod.ready, pod.restarts, pod.namespace
    );
    if is_safe_k8s_token(&pod.name) {
        text.push_str(&format!(
            "\n- Exec: `kubectl exec -it {} -- sh`\n- Logs: `kubectl logs -f {}`",
            pod.name, pod.name
        ));
    }
    text
}

fn pod_secondary(pod: &PodRecord) -> Vec<ItemAction> {
    let mut actions = Vec::new();
    if is_safe_k8s_token(&pod.name) {
        actions.push(item_action(
            "logs",
            "Stream Logs",
            "⌘L",
            ActionKind::PluginExecute,
            serde_json::json!({ "pod": pod.name }).to_string(),
        ));
        actions.push(item_action(
            "port-forward-pod",
            "Port Forward Pod",
            "⌘F",
            ActionKind::CompleteQuery,
            format!("k8s pf {} ", pod.name),
        ));
    }
    actions.push(item_action(
        "copy-pod",
        "Copy Pod Name",
        "⌘C",
        ActionKind::CopyText,
        pod.name.clone(),
    ));
    actions.push(super::guides::refresh_action());
    actions
}
