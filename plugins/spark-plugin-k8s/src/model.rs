//! Shared Kubernetes records. Parsing, items, and actions stay in their own modules.

pub(crate) const ACTIVE_BADGE: &str = "● Active";
pub(crate) const NAV_SCORE: i64 = 2_000_000;
pub(crate) const GUIDE_SCORE: i64 = 1_500_000;
pub(crate) const ACTIVE_SCORE: i64 = 1_000_000;
pub(crate) const ROW_SCORE: i64 = 1_000;
pub(crate) const KUBECTL_INSTALL_URL: &str = "https://kubernetes.io/docs/tasks/tools/";
pub(crate) const NAMESPACE_JSONPATH: &str =
    r#"jsonpath={range .items[*]}{.metadata.name}{"\n"}{end}"#;
pub(crate) const EXEC_TIMEOUT_MS: u64 = 8_000;
pub(crate) const GLOBAL_QUERIES: &[&str] = &[
    "k8s",
    "kube",
    "kubectl",
    "kubernetes",
    "k8s ctx",
    "k8s ns",
    "k8s pf",
    "端口转发",
    "命名空间",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum K8sView {
    Pods,
    Contexts,
    Namespaces,
    PortForward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PortMapping {
    pub local: u16,
    pub remote: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct K8sQuery {
    pub view: K8sView,
    pub filter: String,
    pub port_mapping: Option<PortMapping>,
    pub overview: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KubeContext {
    pub name: String,
    pub cluster: String,
    pub namespace: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KubeConfigSnapshot {
    pub current_context: String,
    pub contexts: Vec<KubeContext>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KubeSnapshot {
    pub path: String,
    pub display_path: String,
    pub found: bool,
    pub current_context: String,
    pub contexts: Vec<KubeContext>,
}

impl KubeSnapshot {
    pub(crate) fn active_namespace(&self) -> String {
        self.contexts
            .iter()
            .find(|ctx| ctx.name == self.current_context)
            .map(|ctx| ctx.namespace.clone())
            .filter(|namespace| !namespace.is_empty())
            .unwrap_or_else(|| "default".to_owned())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct PodRecord {
    pub name: String,
    pub namespace: String,
    pub status: String,
    pub ready: String,
    pub restarts: u64,
    pub ip: String,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ServiceRecord {
    pub name: String,
    pub namespace: String,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ForwardTarget {
    pub kind: &'static str,
    pub name: String,
    pub namespace: String,
    pub mapping: PortMapping,
}

#[derive(Debug, Default)]
pub(crate) struct ContextDraft {
    pub name: String,
    pub cluster: String,
    pub namespace: String,
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum Fetch<T> {
    Ready(T),
    Cancelled,
    Guide(crate::items::ResultItem),
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct NamePayload {
    pub name: String,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct PodPayload {
    pub pod: String,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ForwardPayload {
    pub target: String,
    pub local: u16,
    pub remote: u16,
}
