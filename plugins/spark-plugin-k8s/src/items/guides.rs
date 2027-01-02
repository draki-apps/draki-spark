use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, item_action};

use super::rows::plugin_item;
use crate::model::{GUIDE_SCORE, KUBECTL_INSTALL_URL, ROW_SCORE};

pub(crate) fn refresh_action() -> ItemAction {
    item_action(
        "refresh",
        "Refresh View",
        "⌘R",
        ActionKind::PluginExecute,
        "refresh",
    )
}

pub(crate) fn guide_item(id: &str, title: &str, subtitle: &str, primary: ItemAction) -> ResultItem {
    plugin_item(
        id,
        title,
        subtitle,
        None,
        Some("Kubernetes".to_owned()),
        GUIDE_SCORE,
        primary,
        vec![refresh_action()],
    )
}

pub(crate) fn no_match_item(id: &str, title: &str, subtitle: &str) -> ResultItem {
    plugin_item(
        id,
        title,
        subtitle,
        None,
        Some("Kubernetes".to_owned()),
        ROW_SCORE,
        item_action(id, title, "", ActionKind::CopyText, title),
        vec![refresh_action()],
    )
}

pub(crate) fn missing_kubectl_item() -> ResultItem {
    guide_item(
        "k8s:guide:kubectl-missing",
        "kubectl is not installed — install kubectl and add it to PATH",
        "Install kubectl (e.g. via package manager or OrbStack/Docker Desktop), then press ⌘R",
        item_action(
            "open-kubectl-docs",
            "Install kubectl",
            "",
            ActionKind::OpenUrl,
            KUBECTL_INSTALL_URL,
        ),
    )
}

pub(crate) fn unreachable_item(stderr: &str) -> ResultItem {
    let lowered = stderr.to_ascii_lowercase();
    let title = if lowered.contains("connection refused") || lowered.contains("dial tcp") {
        "Kubernetes cluster is unreachable — start your cluster or check context"
    } else {
        "Kubernetes cluster is unreachable"
    };
    guide_item(
        "k8s:guide:unreachable",
        title,
        &stderr_summary(stderr),
        item_action(
            "copy-cluster-info",
            "Copy command",
            "",
            ActionKind::CopyText,
            "kubectl cluster-info",
        ),
    )
}

pub(crate) fn missing_config_item(display_path: &str) -> ResultItem {
    guide_item(
        "k8s:guide:kubeconfig-missing",
        "No kubeconfig found",
        &format!("Set KUBECONFIG or create {}", display_path.trim()),
        item_action(
            "copy-get-contexts",
            "Copy command",
            "",
            ActionKind::CopyText,
            "kubectl config get-contexts",
        ),
    )
}

pub(crate) fn empty_contexts_item(display_path: &str) -> ResultItem {
    guide_item(
        "k8s:guide:no-contexts",
        "No Kubernetes contexts found",
        &format!("{} has no contexts", display_path.trim()),
        item_action(
            "copy-get-contexts",
            "Copy command",
            "",
            ActionKind::CopyText,
            "kubectl config get-contexts",
        ),
    )
}

pub(crate) fn json_guide(kind: &str) -> ResultItem {
    guide_item(
        &format!("k8s:guide:{kind}-json"),
        "Could not read kubectl output",
        &format!("Expected JSON from kubectl get {kind} -o json"),
        item_action(
            "copy-get-json",
            "Copy command",
            "",
            ActionKind::CopyText,
            format!("kubectl get {kind} -o json"),
        ),
    )
}

pub(crate) fn kubectl_error_item(text: &str) -> ResultItem {
    let lowered = text.to_ascii_lowercase();
    if lowered.contains("failed to run")
        || lowered.contains("not found")
        || lowered.contains("no such file")
        || lowered.contains("command not found")
        || lowered.contains("enoent")
    {
        missing_kubectl_item()
    } else if lowered.contains("timed out") {
        guide_item(
            "k8s:guide:timeout",
            "kubectl timed out",
            "The cluster did not respond within 8 seconds",
            item_action(
                "copy-cluster-info",
                "Copy command",
                "",
                ActionKind::CopyText,
                "kubectl cluster-info",
            ),
        )
    } else {
        unreachable_item(text)
    }
}

pub(crate) fn stderr_summary(stderr: &str) -> String {
    let trimmed = stderr.trim();
    if trimmed.is_empty() {
        "Start your local cluster (OrbStack, Docker Desktop, minikube, kind) or verify VPN/context."
            .to_owned()
    } else {
        truncate_chars(trimmed, 180)
    }
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let keep = max_chars.saturating_sub(1);
    let mut shortened: String = text.chars().take(keep).collect();
    shortened.push('…');
    shortened
}
