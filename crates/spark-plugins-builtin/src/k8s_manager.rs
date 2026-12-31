//! Kubernetes context switching, namespaces, pod exec, and port-forward.

#![cfg_attr(not(test), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::Context;
use serde::Deserialize;
use spark_core::{
    ItemAction, ItemKind, NamedAction, PluginActionOutcome, QueryContext, SearchItem,
};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, HostOs, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "k8s-manager",
    name: "Kubernetes",
    description: "Switch contexts & namespaces, exec into pods, and port-forward",
    trigger: "k8s",
    icon_key: "terminal",
    accent_hex: "#326CE5",
    category: "Developer",
    placeholder: "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward",
    debounce_ms: 120,
};

const ACTIVE_BADGE: &str = "● Active";
const NAV_SCORE: i64 = 2_000_000;
const GUIDE_SCORE: i64 = 1_500_000;
const ACTIVE_SCORE: i64 = 1_000_000;
const ROW_SCORE: i64 = 1_000;
const NS_CACHE_TTL: Duration = Duration::from_secs(15);
const KUBECTL_INSTALL_URL: &str = "https://kubernetes.io/docs/tasks/tools/";
const NAMESPACE_JSONPATH: &str = r#"jsonpath={range .items[*]}{.metadata.name}{"\n"}{end}"#;

const GLOBAL_QUERIES: &[&str] = &[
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
struct KubeSnapshot {
    path: PathBuf,
    found: bool,
    current_context: String,
    contexts: Vec<KubeContext>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PodRecord {
    name: String,
    namespace: String,
    status: String,
    ready: String,
    restarts: u64,
    ip: String,
    ports: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ServiceRecord {
    name: String,
    namespace: String,
    ports: Vec<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ForwardTarget {
    kind: &'static str,
    name: String,
    namespace: String,
    mapping: PortMapping,
}

#[derive(Debug, Default)]
struct ContextDraft {
    name: String,
    cluster: String,
    namespace: String,
}

struct NamespaceCacheEntry {
    key: String,
    stored: Instant,
    names: Vec<String>,
}

enum Fetch<T> {
    Ready(T),
    Cancelled,
    Guide(Box<SearchItem>),
}

#[derive(Debug, Deserialize)]
struct NamePayload {
    name: String,
}

#[derive(Debug, Deserialize)]
struct PodPayload {
    pod: String,
}

#[derive(Debug, Deserialize)]
struct ForwardPayload {
    target: String,
    local: u16,
    remote: u16,
}

#[derive(Default)]
pub(crate) struct K8sManagerPlugin {
    namespaces: Mutex<Option<NamespaceCacheEntry>>,
}

impl K8sManagerPlugin {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let parsed = parse_k8s_query(util::search_text(ctx));
        let Some(snapshot) = load_snapshot(cancel).await else {
            return Vec::new();
        };
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let items = match parsed.view {
            K8sView::Contexts => context_view(&snapshot, &parsed.filter),
            K8sView::Namespaces => self.namespace_view(&snapshot, &parsed.filter, cancel).await,
            K8sView::PortForward => port_forward_view(&snapshot, &parsed, cancel).await,
            K8sView::Pods => pod_view(&snapshot, &parsed, cancel).await,
        };
        if cancel.is_cancelled() {
            Vec::new()
        } else {
            util::finalize(items, ctx.limit)
        }
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        match action_id {
            "use-context" => switch_context(payload, cancel).await,
            "set-namespace" => switch_namespace(payload, cancel).await,
            "exec" => {
                let pod = decode_pod(payload)?;
                let args = build_exec_args(&pod)?;
                launch_in_terminal(&args, cancel).await?;
                Ok(util::outcome(format!("Exec into {pod}"), true))
            }
            "logs" => {
                let pod = decode_pod(payload)?;
                let args = build_logs_args(&pod)?;
                launch_in_terminal(&args, cancel).await?;
                Ok(util::outcome(format!("Streaming logs for {pod}"), true))
            }
            "port-forward" => {
                let forward = decode_forward(payload)?;
                let args = build_forward_args(&forward)?;
                launch_in_terminal(&args, cancel).await?;
                Ok(port_forward_outcome(&forward.target, forward.local))
            }
            other => anyhow::bail!("unsupported kubernetes action `{other}`"),
        }
    }

    async fn namespace_view(
        &self,
        snapshot: &KubeSnapshot,
        filter: &str,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        let current = snapshot.active_namespace();
        let key = namespace_cache_key(snapshot);
        let names = if let Some(names) = self.cached_namespaces(&key) {
            names
        } else {
            match kubectl_stdout(namespace_args(), cancel).await {
                Fetch::Cancelled => return Vec::new(),
                Fetch::Guide(item) => return vec![*item],
                Fetch::Ready(stdout) => {
                    let names = parse_namespace_lines(&stdout);
                    self.remember_namespaces(key, names.clone());
                    names
                }
            }
        };
        if names.is_empty() {
            return vec![guide_item(
                "k8s:guide:no-namespaces",
                "No namespaces found",
                "The cluster returned an empty namespace list",
                ItemAction::CopyText {
                    text: "kubectl get namespaces".to_owned(),
                },
            )];
        }
        items_from_namespaces(&names, &current, filter)
    }

    fn cached_namespaces(&self, key: &str) -> Option<Vec<String>> {
        let guard = util::lock(&self.namespaces);
        let entry = guard.as_ref()?;
        if entry.key == key && cache_is_fresh(entry.stored.elapsed()) {
            Some(entry.names.clone())
        } else {
            None
        }
    }

    fn remember_namespaces(&self, key: String, names: Vec<String>) {
        *util::lock(&self.namespaces) = Some(NamespaceCacheEntry {
            key,
            stored: Instant::now(),
            names,
        });
    }
}

impl BuiltinPlugin for K8sManagerPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

/// Matches global Kubernetes launcher keywords.
pub fn matches_global_query(query: &str) -> bool {
    let normalized = collapse_ws(query).to_ascii_lowercase();
    GLOBAL_QUERIES
        .iter()
        .any(|candidate| *candidate == normalized)
}

pub(crate) fn parse_k8s_query(text: &str) -> K8sQuery {
    let effective = canonical_query(text);
    if effective.is_empty() {
        return K8sQuery {
            view: K8sView::Pods,
            filter: String::new(),
            port_mapping: None,
            overview: true,
        };
    }
    let mut tokens: Vec<&str> = effective.split_whitespace().collect();
    if tokens
        .first()
        .is_some_and(|token| is_launcher_keyword(token))
    {
        tokens.remove(0);
    }
    if tokens.is_empty() {
        return K8sQuery {
            view: K8sView::Pods,
            filter: String::new(),
            port_mapping: None,
            overview: true,
        };
    }
    let head = tokens[0].to_ascii_lowercase();
    let (view, rest) = match head.as_str() {
        "ctx" | "context" | "contexts" => (K8sView::Contexts, &tokens[1..]),
        "ns" | "namespace" | "namespaces" => (K8sView::Namespaces, &tokens[1..]),
        "pf" | "port" | "forward" | "port-forward" | "portforward" => {
            (K8sView::PortForward, &tokens[1..])
        }
        "pod" | "pods" => (K8sView::Pods, &tokens[1..]),
        _ => (K8sView::Pods, tokens.as_slice()),
    };
    if view != K8sView::PortForward {
        return K8sQuery {
            view,
            filter: rest.join(" "),
            port_mapping: None,
            overview: false,
        };
    }
    let mut filter_parts = Vec::new();
    let mut port_mapping = None;
    for token in rest {
        if port_mapping.is_none()
            && let Some(mapping) = parse_port_mapping(token)
        {
            port_mapping = Some(mapping);
            continue;
        }
        filter_parts.push(*token);
    }
    K8sQuery {
        view,
        filter: filter_parts.join(" "),
        port_mapping,
        overview: false,
    }
}

pub(crate) fn default_port_mapping(remote: u16) -> PortMapping {
    let local = if remote < 1024 {
        remote.saturating_add(8000)
    } else {
        remote
    };
    PortMapping { local, remote }
}

pub(crate) fn is_safe_k8s_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() || bytes.len() > 253 || bytes[0] == b'-' {
        return false;
    }
    bytes.iter().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'/' | b'@' | b'-')
    })
}

pub(crate) fn parse_kubeconfig(text: &str) -> KubeConfigSnapshot {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut current_context = String::new();
    let mut contexts = Vec::new();
    let mut in_contexts = false;
    let mut draft: Option<ContextDraft> = None;

    for raw in text.lines() {
        let Some((indent, trimmed)) = yaml_line(raw) else {
            continue;
        };
        if trimmed == "---" || trimmed == "..." {
            finish_draft(&mut draft, &mut contexts);
            in_contexts = false;
            continue;
        }
        if in_contexts && let Some(rest) = list_rest(trimmed) {
            finish_draft(&mut draft, &mut contexts);
            let mut next = ContextDraft::default();
            if !rest.is_empty() {
                apply_yaml(&mut next, rest);
            }
            draft = Some(next);
            continue;
        }
        if indent == 0 {
            if let Some((key, value)) = yaml_kv(trimmed) {
                if key == "current-context" {
                    finish_draft(&mut draft, &mut contexts);
                    in_contexts = false;
                    if current_context.is_empty() {
                        let cleaned = unquote(value);
                        if !cleaned.is_empty() {
                            current_context = cleaned;
                        }
                    }
                    continue;
                }
                if key == "contexts" {
                    finish_draft(&mut draft, &mut contexts);
                    in_contexts = true;
                    continue;
                }
            }
            if in_contexts {
                finish_draft(&mut draft, &mut contexts);
                in_contexts = false;
            }
            continue;
        }
        if in_contexts && let Some(current) = draft.as_mut() {
            apply_yaml(current, trimmed);
        }
    }
    finish_draft(&mut draft, &mut contexts);
    KubeConfigSnapshot {
        current_context,
        contexts,
    }
}

fn parse_pod_list(text: &str) -> anyhow::Result<Vec<PodRecord>> {
    let value: serde_json::Value = serde_json::from_str(text).context("parse pod list")?;
    let items = list_items(&value)?;
    Ok(items.iter().filter_map(parse_pod).collect())
}

fn parse_service_list(text: &str) -> anyhow::Result<Vec<ServiceRecord>> {
    let value: serde_json::Value = serde_json::from_str(text).context("parse service list")?;
    let items = list_items(&value)?;
    Ok(items.iter().filter_map(parse_service).collect())
}

pub(crate) fn parse_namespace_lines(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let mut name = line.trim();
        if let Some(rest) = name.strip_prefix("namespace/") {
            name = rest.trim();
        }
        if is_safe_k8s_token(name) && !names.iter().any(|existing| existing == name) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    names
}

fn canonical_query(text: &str) -> String {
    let collapsed = collapse_ws(text);
    match collapsed.to_ascii_lowercase().as_str() {
        "端口转发" => "pf".to_owned(),
        "命名空间" => "ns".to_owned(),
        "k8s" | "kube" | "kubectl" | "kubernetes" => String::new(),
        "k8s ctx" | "k8s context" | "k8s contexts" => "ctx".to_owned(),
        "k8s ns" | "k8s namespace" | "k8s namespaces" => "ns".to_owned(),
        "k8s pf" | "k8s port" | "k8s forward" | "k8s port-forward" => "pf".to_owned(),
        _ => collapsed,
    }
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_launcher_keyword(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "k8s" | "kube" | "kubectl" | "kubernetes"
    )
}

fn parse_port_mapping(token: &str) -> Option<PortMapping> {
    let (local, remote) = token.split_once(':')?;
    if remote.contains(':') {
        return None;
    }
    let local = parse_port_token(local)?;
    let remote = parse_port_token(remote)?;
    Some(PortMapping { local, remote })
}

fn parse_port_token(token: &str) -> Option<u16> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port = token.parse::<u16>().ok()?;
    if port == 0 { None } else { Some(port) }
}

fn cache_is_fresh(age: Duration) -> bool {
    age < NS_CACHE_TTL
}

fn require_token(token: &str) -> anyhow::Result<&str> {
    if is_safe_k8s_token(token) {
        Ok(token)
    } else {
        anyhow::bail!("invalid kubernetes identifier")
    }
}

fn require_forward_target(target: &str) -> anyhow::Result<&str> {
    let target = require_token(target)?;
    let Some((kind, name)) = target.split_once('/') else {
        anyhow::bail!("invalid kubernetes identifier");
    };
    if !matches!(kind, "svc" | "pod")
        || name.is_empty()
        || name.contains('/')
        || !is_safe_k8s_token(name)
    {
        anyhow::bail!("invalid kubernetes identifier");
    }
    Ok(target)
}

fn yaml_line(raw: &str) -> Option<(usize, &str)> {
    let stripped = strip_comment(raw);
    let trimmed = stripped.trim();
    if trimmed.is_empty() {
        return None;
    }
    let indent = stripped
        .chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .count();
    Some((indent, trimmed))
}

fn strip_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (index, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => return &line[..index],
            _ => {}
        }
    }
    line
}

fn list_rest(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('-')?.trim();
    if rest.is_empty() || rest.starts_with('{') || yaml_kv(rest).is_some() {
        Some(rest)
    } else {
        None
    }
}

fn yaml_kv(text: &str) -> Option<(&str, &str)> {
    let (key, value) = text.split_once(':')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return None;
    }
    Some((key, value.trim()))
}

fn apply_yaml(draft: &mut ContextDraft, text: &str) {
    let Some((key, value)) = yaml_kv(text) else {
        return;
    };
    if value.starts_with('{') {
        apply_inline(draft, value);
        return;
    }
    if value.is_empty() || value == "|" || value == ">" || value.starts_with(['|', '>']) {
        return;
    }
    let cleaned = unquote(value);
    if cleaned.is_empty() {
        return;
    }
    match key {
        "name" if draft.name.is_empty() => draft.name = cleaned,
        "cluster" if draft.cluster.is_empty() => draft.cluster = cleaned,
        "namespace" if draft.namespace.is_empty() => draft.namespace = cleaned,
        _ => {}
    }
}

fn apply_inline(draft: &mut ContextDraft, value: &str) {
    let inner = value.trim();
    let inner = inner.strip_prefix('{').unwrap_or(inner);
    let inner = inner.strip_suffix('}').unwrap_or(inner);
    for part in inner.split(',') {
        let part = part.trim();
        if !part.is_empty() {
            apply_yaml(draft, part);
        }
    }
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    let first = value.chars().next();
    let last = value.chars().next_back();
    if value.len() >= 2 && first == last && matches!(first, Some('\'') | Some('"')) {
        return value[1..value.len() - 1].to_owned();
    }
    value.to_owned()
}

fn finish_draft(draft: &mut Option<ContextDraft>, contexts: &mut Vec<KubeContext>) {
    let Some(draft) = draft.take() else {
        return;
    };
    if draft.name.is_empty() {
        return;
    }
    let namespace = if draft.namespace.is_empty() {
        "default".to_owned()
    } else {
        draft.namespace
    };
    contexts.push(KubeContext {
        name: draft.name,
        cluster: draft.cluster,
        namespace,
    });
}

fn list_items(value: &serde_json::Value) -> anyhow::Result<&[serde_json::Value]> {
    match value.get("items") {
        Some(items) if items.is_null() => Ok(&[]),
        Some(items) => items
            .as_array()
            .map(Vec::as_slice)
            .context("kubernetes list items are not an array"),
        None if value.is_object() => Ok(&[]),
        None => anyhow::bail!("kubernetes list is missing items"),
    }
}

fn parse_pod(item: &serde_json::Value) -> Option<PodRecord> {
    let name = item.pointer("/metadata/name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let namespace = item
        .pointer("/metadata/namespace")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|namespace| !namespace.is_empty())
        .unwrap_or("default");
    let ip = item
        .pointer("/status/podIP")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    Some(PodRecord {
        name: name.to_owned(),
        namespace: namespace.to_owned(),
        status: pod_status(item),
        ready: ready_fraction(item),
        restarts: restart_total(item),
        ip,
        ports: container_ports(item),
    })
}

fn parse_service(item: &serde_json::Value) -> Option<ServiceRecord> {
    let name = item.pointer("/metadata/name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let namespace = item
        .pointer("/metadata/namespace")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|namespace| !namespace.is_empty())
        .unwrap_or("default");
    Some(ServiceRecord {
        name: name.to_owned(),
        namespace: namespace.to_owned(),
        ports: service_ports(item),
    })
}

fn pod_status(item: &serde_json::Value) -> String {
    let mut waiting = Vec::new();
    if let Some(statuses) = item
        .pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
    {
        for status in statuses {
            if let Some(reason) = status
                .pointer("/state/waiting/reason")
                .and_then(|value| value.as_str())
                .filter(|reason| !reason.is_empty())
            {
                waiting.push(reason);
            }
        }
    }
    if let Some(reason) = waiting
        .iter()
        .copied()
        .find(|reason| *reason == "CrashLoopBackOff")
    {
        return reason.to_owned();
    }
    if let Some(reason) = waiting.first() {
        return (*reason).to_owned();
    }
    item.pointer("/status/phase")
        .and_then(|value| value.as_str())
        .filter(|phase| !phase.is_empty())
        .unwrap_or("Unknown")
        .to_owned()
}

fn ready_fraction(item: &serde_json::Value) -> String {
    if let Some(statuses) = item
        .pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
    {
        let ready = statuses
            .iter()
            .filter(|status| {
                status
                    .get("ready")
                    .and_then(|value| value.as_bool())
                    .unwrap_or(false)
            })
            .count();
        return format!("{ready}/{}", statuses.len());
    }
    let total = item
        .pointer("/spec/containers")
        .and_then(|value| value.as_array())
        .map(Vec::len)
        .unwrap_or(0);
    format!("0/{total}")
}

fn restart_total(item: &serde_json::Value) -> u64 {
    item.pointer("/status/containerStatuses")
        .and_then(|value| value.as_array())
        .map(|statuses| {
            statuses
                .iter()
                .map(|status| {
                    status
                        .get("restartCount")
                        .and_then(|value| value.as_u64())
                        .unwrap_or(0)
                })
                .sum()
        })
        .unwrap_or(0)
}

fn container_ports(item: &serde_json::Value) -> Vec<u16> {
    let mut ports = Vec::new();
    let Some(containers) = item
        .pointer("/spec/containers")
        .and_then(|value| value.as_array())
    else {
        return ports;
    };
    for container in containers {
        let Some(port_list) = container.get("ports").and_then(|value| value.as_array()) else {
            continue;
        };
        for port in port_list {
            if let Some(number) = json_u16(port.get("containerPort"))
                && !ports.contains(&number)
            {
                ports.push(number);
            }
        }
    }
    ports.sort_unstable();
    ports
}

fn service_ports(item: &serde_json::Value) -> Vec<u16> {
    let mut ports = Vec::new();
    let Some(port_list) = item
        .pointer("/spec/ports")
        .and_then(|value| value.as_array())
    else {
        return ports;
    };
    for port in port_list {
        if let Some(number) = json_u16(port.get("port"))
            && !ports.contains(&number)
        {
            ports.push(number);
        }
    }
    ports.sort_unstable();
    ports
}

fn json_u16(value: Option<&serde_json::Value>) -> Option<u16> {
    let value = value?;
    if let Some(number) = value.as_u64() {
        return u16::try_from(number).ok();
    }
    value.as_str().and_then(parse_port_token)
}

impl KubeSnapshot {
    fn active_namespace(&self) -> String {
        self.contexts
            .iter()
            .find(|ctx| ctx.name == self.current_context)
            .map(|ctx| ctx.namespace.clone())
            .filter(|namespace| !namespace.is_empty())
            .unwrap_or_else(|| "default".to_owned())
    }
}

fn namespace_cache_key(snapshot: &KubeSnapshot) -> String {
    format!("{}|{}", snapshot.path.display(), snapshot.current_context)
}

fn read_kubeconfig_at(path: &Path) -> KubeSnapshot {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let parsed = parse_kubeconfig(&text);
            KubeSnapshot {
                path: path.to_path_buf(),
                found: true,
                current_context: parsed.current_context,
                contexts: parsed.contexts,
            }
        }
        Err(_) => KubeSnapshot {
            path: path.to_path_buf(),
            found: false,
            current_context: String::new(),
            contexts: Vec::new(),
        },
    }
}

fn default_kubeconfig_path() -> PathBuf {
    if let Ok(raw) = std::env::var("KUBECONFIG") {
        let separator = if cfg!(windows) { ';' } else { ':' };
        if let Some(path) = split_kubeconfig_list(&raw, separator).into_iter().next() {
            return path;
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".kube")
        .join("config")
}

fn split_kubeconfig_list(raw: &str, separator: char) -> Vec<PathBuf> {
    raw.split(separator)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn context_view(snapshot: &KubeSnapshot, filter: &str) -> Vec<SearchItem> {
    if !snapshot.found {
        return vec![missing_config_item(&snapshot.path)];
    }
    if snapshot.contexts.is_empty() {
        return vec![empty_contexts_item(&snapshot.path)];
    }
    items_from_contexts(&snapshot.contexts, &snapshot.current_context, filter)
}

async fn pod_view(
    snapshot: &KubeSnapshot,
    query: &K8sQuery,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let namespace = snapshot.active_namespace();
    match kubectl_stdout(get_json_args("pods", Some(namespace.as_str())), cancel).await {
        Fetch::Cancelled => Vec::new(),
        Fetch::Guide(item) => with_overview(snapshot, query.overview, *item),
        Fetch::Ready(stdout) => match parse_pod_list(&stdout) {
            Ok(pods) => items_from_pods(snapshot, &pods, &query.filter, query.overview),
            Err(_) => with_overview(snapshot, query.overview, json_guide("pods")),
        },
    }
}

async fn port_forward_view(
    snapshot: &KubeSnapshot,
    query: &K8sQuery,
    cancel: &CancellationToken,
) -> Vec<SearchItem> {
    let namespace = snapshot.active_namespace();
    let (services, pods) = tokio::join!(
        kubectl_stdout(get_json_args("svc", Some(namespace.as_str())), cancel),
        kubectl_stdout(get_json_args("pods", Some(namespace.as_str())), cancel),
    );
    if fetch_cancelled(&services) || fetch_cancelled(&pods) {
        return Vec::new();
    }
    let mut guides = Vec::new();
    let service_rows = take_parsed(services, &mut guides, "svc", parse_service_list);
    let pod_rows = take_parsed(pods, &mut guides, "pods", parse_pod_list);
    if service_rows.is_empty() && pod_rows.is_empty() && !guides.is_empty() {
        return vec![guides.remove(0)];
    }
    let targets = collect_forward_targets(&service_rows, &pod_rows, query.port_mapping);
    let mut items = items_from_forward_targets(&targets, &query.filter);
    if items.is_empty() {
        items.push(forward_empty_hint(query, targets.is_empty()));
    }
    if let Some(guide) = guides.into_iter().next() {
        items.push(guide);
    }
    util::sort_items(&mut items);
    items
}

fn fetch_cancelled<T>(fetch: &Fetch<T>) -> bool {
    matches!(fetch, Fetch::Cancelled)
}

fn take_parsed<T>(
    fetch: Fetch<String>,
    guides: &mut Vec<SearchItem>,
    kind: &str,
    parse: impl FnOnce(&str) -> anyhow::Result<Vec<T>>,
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
            guides.push(*item);
            Vec::new()
        }
        Fetch::Cancelled => Vec::new(),
    }
}

fn forward_empty_hint(query: &K8sQuery, nothing_exposed: bool) -> SearchItem {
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

async fn kubectl_stdout(args: Vec<String>, cancel: &CancellationToken) -> Fetch<String> {
    if cancel.is_cancelled() {
        return Fetch::Cancelled;
    }
    let Some(kubectl) = find_kubectl() else {
        return Fetch::Guide(Box::new(missing_kubectl_item()));
    };
    match util::run_command(&ShellCommand::new(kubectl, args), cancel).await {
        Err(err) => {
            let text = format!("{err:#}");
            if cancel.is_cancelled() || text.to_ascii_lowercase().contains("cancelled") {
                Fetch::Cancelled
            } else {
                Fetch::Guide(Box::new(kubectl_error_item(&err)))
            }
        }
        Ok(output) if !output.ok => Fetch::Guide(Box::new(unreachable_item(&output.stderr))),
        Ok(output) => Fetch::Ready(output.stdout),
    }
}

fn find_kubectl() -> Option<PathBuf> {
    let mut extra = vec![
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
        PathBuf::from("/home/linuxbrew/.linuxbrew/bin"),
        PathBuf::from("/snap/bin"),
    ];
    if let Some(home) = dirs::home_dir() {
        extra.push(home.join(".local").join("bin"));
        extra.push(home.join("bin"));
    }
    util::find_executable(&["kubectl"], &extra, &[])
}

fn namespace_args() -> Vec<String> {
    vec![
        "get".to_owned(),
        "namespaces".to_owned(),
        "-o".to_owned(),
        NAMESPACE_JSONPATH.to_owned(),
    ]
}

fn get_json_args(kind: &str, namespace: Option<&str>) -> Vec<String> {
    let mut args = vec!["get".to_owned(), kind.to_owned()];
    if let Some(namespace) = namespace.filter(|name| is_safe_k8s_token(name)) {
        args.push("-n".to_owned());
        args.push(namespace.to_owned());
    }
    args.push("-o".to_owned());
    args.push("json".to_owned());
    args
}

fn navigation_items(snapshot: &KubeSnapshot) -> Vec<SearchItem> {
    let context = if snapshot.current_context.is_empty() {
        "none"
    } else {
        snapshot.current_context.as_str()
    };
    let namespace = snapshot.active_namespace();
    let context_subtitle = snapshot
        .contexts
        .iter()
        .find(|item| item.name == snapshot.current_context)
        .map(context_subtitle)
        .unwrap_or_else(|| "Switch context".to_owned());
    vec![
        plugin_item(
            "k8s:nav:context",
            format!("Context: {context}"),
            context_subtitle,
            None,
            None,
            NAV_SCORE,
            ItemAction::CompleteQuery {
                query: "k8s ctx ".to_owned(),
            },
            Vec::new(),
        ),
        plugin_item(
            "k8s:nav:namespace",
            format!("Namespace: {namespace}"),
            "Switch namespace",
            None,
            None,
            NAV_SCORE,
            ItemAction::CompleteQuery {
                query: "k8s ns ".to_owned(),
            },
            Vec::new(),
        ),
        plugin_item(
            "k8s:nav:port-forward",
            "Port Forward…",
            "Services and running pods",
            None,
            None,
            NAV_SCORE,
            ItemAction::CompleteQuery {
                query: "k8s pf ".to_owned(),
            },
            Vec::new(),
        ),
    ]
}

fn with_overview(snapshot: &KubeSnapshot, overview: bool, item: SearchItem) -> Vec<SearchItem> {
    let mut items = if overview {
        navigation_items(snapshot)
    } else {
        Vec::new()
    };
    items.push(item);
    util::sort_items(&mut items);
    items
}

fn items_from_contexts(contexts: &[KubeContext], current: &str, filter: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
    let mut items = Vec::new();
    for ctx in contexts {
        let Some(mut score) = scorer.score(&[
            ctx.name.as_str(),
            ctx.cluster.as_str(),
            ctx.namespace.as_str(),
        ]) else {
            continue;
        };
        score += ROW_SCORE;
        let active = ctx.name == current;
        if active {
            score += ACTIVE_SCORE;
        }
        let primary = if is_safe_k8s_token(&ctx.name) {
            execute_action(
                "use-context",
                &serde_json::json!({ "name": ctx.name }).to_string(),
            )
        } else {
            ItemAction::CopyText {
                text: ctx.name.clone(),
            }
        };
        items.push(plugin_item(
            format!("k8s:ctx:{}", ctx.name),
            ctx.name.clone(),
            context_subtitle(ctx),
            None,
            active.then(|| ACTIVE_BADGE.to_owned()),
            score,
            primary,
            vec![util::named(
                "copy-context",
                "Copy Context Name",
                "⌘C",
                ItemAction::CopyText {
                    text: ctx.name.clone(),
                },
            )],
        ));
    }
    if items.is_empty() {
        items.push(no_match_item(
            "k8s:hint:ctx",
            "No matching contexts",
            if filter.is_empty() {
                "The kubeconfig has no matching context"
            } else {
                filter
            },
        ));
    }
    util::sort_items(&mut items);
    items
}

fn context_subtitle(ctx: &KubeContext) -> String {
    let namespace = if ctx.namespace.is_empty() {
        "default"
    } else {
        ctx.namespace.as_str()
    };
    if ctx.cluster.is_empty() {
        namespace.to_owned()
    } else {
        format!("{} · {namespace}", ctx.cluster)
    }
}

fn items_from_namespaces(names: &[String], current: &str, filter: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
    let mut items = Vec::new();
    for name in names {
        let Some(mut score) = scorer.score(&[name.as_str()]) else {
            continue;
        };
        score += ROW_SCORE;
        let active = name == current;
        if active {
            score += ACTIVE_SCORE;
        }
        let primary = if is_safe_k8s_token(name) {
            execute_action(
                "set-namespace",
                &serde_json::json!({ "name": name }).to_string(),
            )
        } else {
            ItemAction::CopyText { text: name.clone() }
        };
        let subtitle = if active {
            "Current namespace"
        } else {
            "Namespace"
        };
        items.push(plugin_item(
            format!("k8s:ns:{name}"),
            name.clone(),
            subtitle,
            None,
            active.then(|| ACTIVE_BADGE.to_owned()),
            score,
            primary,
            vec![util::named(
                "copy-namespace",
                "Copy Namespace",
                "⌘C",
                ItemAction::CopyText { text: name.clone() },
            )],
        ));
    }
    if items.is_empty() {
        items.push(no_match_item(
            "k8s:hint:ns",
            "No matching namespaces",
            if filter.is_empty() {
                "The cluster has no matching namespace"
            } else {
                filter
            },
        ));
    }
    util::sort_items(&mut items);
    items
}

fn items_from_pods(
    snapshot: &KubeSnapshot,
    pods: &[PodRecord],
    filter: &str,
    overview: bool,
) -> Vec<SearchItem> {
    let mut items = if overview {
        navigation_items(snapshot)
    } else {
        Vec::new()
    };
    let rows = pod_row_items(pods, filter);
    let matched = !rows.is_empty();
    items.extend(rows);
    if !matched {
        if overview || filter.is_empty() {
            let namespace = snapshot.active_namespace();
            items.push(no_match_item(
                "k8s:hint:no-pods",
                "No pods in this namespace",
                &namespace,
            ));
        } else {
            items.push(no_match_item(
                "k8s:hint:pod-filter",
                "No matching pods",
                filter,
            ));
        }
    }
    util::sort_items(&mut items);
    items
}

fn pod_row_items(pods: &[PodRecord], filter: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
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
        let primary = if is_safe_k8s_token(&pod.name) {
            execute_action("exec", &serde_json::json!({ "pod": pod.name }).to_string())
        } else {
            ItemAction::CopyText {
                text: pod.name.clone(),
            }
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

fn pod_secondary(pod: &PodRecord) -> Vec<NamedAction> {
    let mut actions = Vec::new();
    if is_safe_k8s_token(&pod.name) {
        actions.push(util::named(
            "logs",
            "Stream Logs",
            "⌘L",
            execute_action("logs", &serde_json::json!({ "pod": pod.name }).to_string()),
        ));
        actions.push(util::named(
            "port-forward-pod",
            "Port Forward Pod",
            "⌘F",
            ItemAction::CompleteQuery {
                query: format!("k8s pf {} ", pod.name),
            },
        ));
    }
    actions.push(util::named(
        "copy-pod",
        "Copy Pod Name",
        "⌘C",
        ItemAction::CopyText {
            text: pod.name.clone(),
        },
    ));
    actions
}

fn collect_forward_targets(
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
    if let Some(mapping) = explicit {
        targets.push(ForwardTarget {
            kind: "svc",
            name: service.name.clone(),
            namespace: service.namespace.clone(),
            mapping,
        });
        return;
    }
    for remote in &service.ports {
        targets.push(ForwardTarget {
            kind: "svc",
            name: service.name.clone(),
            namespace: service.namespace.clone(),
            mapping: default_port_mapping(*remote),
        });
    }
}

fn push_pod_targets(
    targets: &mut Vec<ForwardTarget>,
    pod: &PodRecord,
    explicit: Option<PortMapping>,
) {
    if !is_safe_k8s_token(&pod.name) {
        return;
    }
    if let Some(mapping) = explicit {
        targets.push(ForwardTarget {
            kind: "pod",
            name: pod.name.clone(),
            namespace: pod.namespace.clone(),
            mapping,
        });
        return;
    }
    for remote in &pod.ports {
        targets.push(ForwardTarget {
            kind: "pod",
            name: pod.name.clone(),
            namespace: pod.namespace.clone(),
            mapping: default_port_mapping(*remote),
        });
    }
}

fn items_from_forward_targets(targets: &[ForwardTarget], filter: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(filter);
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
        let target_ref = format!("{}/{}", target.kind, target.name);
        let command = forward_command(target);
        let url = forward_url(target.mapping.local);
        let open_label = format!("Open {url}");
        let primary = if is_safe_k8s_token(&target_ref) {
            execute_action(
                "port-forward",
                &serde_json::json!({
                    "target": target_ref,
                    "local": target.mapping.local,
                    "remote": target.mapping.remote,
                })
                .to_string(),
            )
        } else {
            ItemAction::CopyText {
                text: target.name.clone(),
            }
        };
        items.push(plugin_item(
            format!(
                "k8s:pf:{}:{}:{}:{}:{}",
                target.kind,
                target.namespace,
                target.name,
                target.mapping.local,
                target.mapping.remote
            ),
            title,
            forward_subtitle(target),
            Some(format!("`{command}`")),
            None,
            score + ROW_SCORE,
            primary,
            vec![
                util::named(
                    "copy-pf",
                    "Copy Port-Forward Command",
                    "⌘C",
                    ItemAction::CopyText { text: command },
                ),
                util::named("open-pf", &open_label, "⌘O", ItemAction::OpenUrl { url }),
            ],
        ));
    }
    items
}

fn forward_title(target: &ForwardTarget) -> String {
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

fn forward_command(target: &ForwardTarget) -> String {
    format!(
        "kubectl port-forward {}/{} {}:{}",
        target.kind, target.name, target.mapping.local, target.mapping.remote
    )
}

fn forward_url(local: u16) -> String {
    format!("http://127.0.0.1:{local}")
}

fn execute_action(action_id: &str, payload: &str) -> ItemAction {
    ItemAction::ExecutePlugin {
        plugin_id: META.id.to_owned(),
        action_id: action_id.to_owned(),
        payload: payload.to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn plugin_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    preview: Option<String>,
    badge: Option<String>,
    score: i64,
    primary: ItemAction,
    secondary: Vec<NamedAction>,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        kind: ItemKind::Plugin,
        icon_key: META.icon_key.to_owned(),
        path: None,
        preview_text: preview,
        badge,
        score,
        primary,
        secondary,
    })
}

fn guide_item(id: &str, title: &str, subtitle: &str, primary: ItemAction) -> SearchItem {
    plugin_item(
        id,
        title,
        subtitle,
        None,
        Some("Kubernetes".to_owned()),
        GUIDE_SCORE,
        primary,
        Vec::new(),
    )
}

fn no_match_item(id: &str, title: &str, subtitle: &str) -> SearchItem {
    plugin_item(
        id,
        title,
        subtitle,
        None,
        Some("Kubernetes".to_owned()),
        ROW_SCORE,
        ItemAction::CopyText {
            text: title.to_owned(),
        },
        Vec::new(),
    )
}

fn missing_kubectl_item() -> SearchItem {
    guide_item(
        "k8s:guide:kubectl-missing",
        "kubectl is not installed",
        "Install kubectl and make sure it is on PATH",
        ItemAction::OpenUrl {
            url: KUBECTL_INSTALL_URL.to_owned(),
        },
    )
}

fn unreachable_item(stderr: &str) -> SearchItem {
    guide_item(
        "k8s:guide:unreachable",
        "Kubernetes cluster is unreachable",
        &stderr_summary(stderr),
        ItemAction::CopyText {
            text: "kubectl cluster-info".to_owned(),
        },
    )
}

fn missing_config_item(path: &Path) -> SearchItem {
    guide_item(
        "k8s:guide:kubeconfig-missing",
        "No kubeconfig found",
        &format!("Set KUBECONFIG or create {}", util::shorten_path(path)),
        ItemAction::CopyText {
            text: "kubectl config get-contexts".to_owned(),
        },
    )
}

fn empty_contexts_item(path: &Path) -> SearchItem {
    guide_item(
        "k8s:guide:no-contexts",
        "No Kubernetes contexts found",
        &format!("{} has no contexts", util::shorten_path(path)),
        ItemAction::CopyText {
            text: "kubectl config get-contexts".to_owned(),
        },
    )
}

fn json_guide(kind: &str) -> SearchItem {
    guide_item(
        &format!("k8s:guide:{kind}-json"),
        "Could not read kubectl output",
        &format!("Expected JSON from kubectl get {kind} -o json"),
        ItemAction::CopyText {
            text: format!("kubectl get {kind} -o json"),
        },
    )
}

fn kubectl_error_item(err: &anyhow::Error) -> SearchItem {
    let text = format!("{err:#}");
    let lowered = text.to_ascii_lowercase();
    if lowered.contains("failed to run")
        || lowered.contains("not found")
        || lowered.contains("no such file")
    {
        missing_kubectl_item()
    } else if lowered.contains("timed out") {
        guide_item(
            "k8s:guide:timeout",
            "kubectl timed out",
            "The cluster did not respond within 15 seconds",
            ItemAction::CopyText {
                text: "kubectl cluster-info".to_owned(),
            },
        )
    } else {
        unreachable_item(&text)
    }
}

fn stderr_summary(stderr: &str) -> String {
    let trimmed = stderr.trim();
    if trimmed.is_empty() {
        "kubectl exited with an error".to_owned()
    } else {
        util::truncate_chars(trimmed, 180)
    }
}

fn decode_name(payload: &str) -> anyhow::Result<String> {
    let parsed: NamePayload =
        serde_json::from_str(payload).context("invalid kubernetes action payload")?;
    Ok(parsed.name)
}

fn decode_pod(payload: &str) -> anyhow::Result<String> {
    let parsed: PodPayload =
        serde_json::from_str(payload).context("invalid kubernetes action payload")?;
    Ok(parsed.pod)
}

fn decode_forward(payload: &str) -> anyhow::Result<ForwardPayload> {
    serde_json::from_str(payload).context("invalid kubernetes action payload")
}

fn build_exec_args(pod: &str) -> anyhow::Result<Vec<String>> {
    let pod = require_token(pod)?;
    Ok(vec![
        "kubectl".to_owned(),
        "exec".to_owned(),
        "-it".to_owned(),
        pod.to_owned(),
        "--".to_owned(),
        "sh".to_owned(),
    ])
}

fn build_logs_args(pod: &str) -> anyhow::Result<Vec<String>> {
    let pod = require_token(pod)?;
    Ok(vec![
        "kubectl".to_owned(),
        "logs".to_owned(),
        "-f".to_owned(),
        pod.to_owned(),
    ])
}

fn build_forward_args(payload: &ForwardPayload) -> anyhow::Result<Vec<String>> {
    let target = require_forward_target(&payload.target)?.to_owned();
    if payload.local == 0 || payload.remote == 0 {
        anyhow::bail!("invalid kubernetes port");
    }
    let mapping = format!("{}:{}", payload.local, payload.remote);
    require_token(&mapping)?;
    Ok(vec![
        "kubectl".to_owned(),
        "port-forward".to_owned(),
        target,
        mapping,
    ])
}

async fn switch_context(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let name = decode_name(payload)?;
    let name = require_token(&name)?.to_owned();
    let kubectl = find_kubectl().context("kubectl is not installed")?;
    let command = ShellCommand::new(kubectl, ["config", "use-context", name.as_str()]);
    let output = util::run_command(&command, cancel).await?;
    if !output.ok {
        return Err(util::command_error("kubectl", &output));
    }
    Ok(switched_context_outcome(&name))
}

async fn switch_namespace(
    payload: &str,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let name = decode_name(payload)?;
    let name = require_token(&name)?.to_owned();
    let flag = format!("--namespace={name}");
    let kubectl = find_kubectl().context("kubectl is not installed")?;
    let command = ShellCommand::new(
        kubectl,
        [
            "config".to_owned(),
            "set-context".to_owned(),
            "--current".to_owned(),
            flag,
        ],
    );
    let output = util::run_command(&command, cancel).await?;
    if !output.ok {
        return Err(util::command_error("kubectl", &output));
    }
    Ok(switched_namespace_outcome(&name))
}

fn switched_context_outcome(name: &str) -> PluginActionOutcome {
    util::outcome(format!("Switched k8s context to {name}"), false)
}

fn switched_namespace_outcome(name: &str) -> PluginActionOutcome {
    util::outcome(format!("Switched namespace to {name}"), false)
}

fn port_forward_outcome(target: &str, local: u16) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: true,
        toast: Some(format!("Port-forwarding {target} → localhost:{local}")),
        copy_text: Some(forward_url(local)),
        ..PluginActionOutcome::default()
    }
}

fn validate_terminal_argv(args: &[String]) -> anyhow::Result<()> {
    if args.first().map(String::as_str) != Some("kubectl") {
        anyhow::bail!("refusing to launch a non-kubectl command");
    }
    if args.iter().any(|arg| !is_launch_arg(arg)) {
        anyhow::bail!("invalid kubernetes identifier");
    }
    Ok(())
}

fn is_launch_arg(arg: &str) -> bool {
    matches!(arg, "--" | "-it" | "-f") || (is_safe_k8s_token(arg) && !arg.starts_with('-'))
}

async fn launch_in_terminal(argv: &[String], cancel: &CancellationToken) -> anyhow::Result<()> {
    validate_terminal_argv(argv)?;
    let command = terminal_launch_command(argv);
    util::spawn_detached(&command, cancel)
        .await
        .context("failed to open a terminal")?;
    Ok(())
}

fn terminal_launch_command(argv: &[String]) -> ShellCommand {
    match util::host_os() {
        HostOs::Macos => terminal_shell_command(HostOs::Macos, None, false, false, argv),
        HostOs::Linux => {
            let preferred = std::env::var("TERMINAL").ok();
            let has_gnome = util::find_executable(&["gnome-terminal"], &[], &[]).is_some();
            terminal_shell_command(HostOs::Linux, preferred.as_deref(), has_gnome, false, argv)
        }
        HostOs::Windows => {
            let has_wt = util::find_executable(&["wt"], &[], &[]).is_some();
            terminal_shell_command(HostOs::Windows, None, false, has_wt, argv)
        }
    }
}

fn terminal_shell_command(
    os: HostOs,
    terminal_env: Option<&str>,
    has_gnome_terminal: bool,
    has_windows_terminal: bool,
    argv: &[String],
) -> ShellCommand {
    match os {
        HostOs::Macos => macos_terminal(argv),
        HostOs::Linux => {
            let preferred = terminal_env
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let program = if let Some(program) = preferred {
                program.to_owned()
            } else if has_gnome_terminal {
                "gnome-terminal".to_owned()
            } else {
                "xterm".to_owned()
            };
            let flag = if program_name(&program) == "gnome-terminal" {
                "--"
            } else {
                "-e"
            };
            let mut args = vec![flag.to_owned()];
            args.extend(argv.iter().cloned());
            ShellCommand::new(program, args)
        }
        HostOs::Windows => {
            if has_windows_terminal {
                let mut args = vec![
                    "-w".to_owned(),
                    "0".to_owned(),
                    "new-tab".to_owned(),
                    "--".to_owned(),
                ];
                args.extend(argv.iter().cloned());
                ShellCommand::new("wt", args)
            } else {
                let mut args = vec!["/k".to_owned()];
                args.extend(argv.iter().cloned());
                ShellCommand::new("cmd", args)
            }
        }
    }
}

fn program_name(program: &str) -> String {
    let name = Path::new(program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(program)
        .to_ascii_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

fn macos_terminal(argv: &[String]) -> ShellCommand {
    let command = argv.join(" ");
    let script = format!(
        "tell application \"Terminal\" to do script \"{}\"",
        escape_applescript(&command)
    );
    ShellCommand::new("osascript", ["-e".to_owned(), script])
}

fn escape_applescript(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn load_snapshot(
    cancel: &CancellationToken,
) -> impl std::future::Future<Output = Option<KubeSnapshot>> + Send + '_ {
    let path = default_kubeconfig_path();
    async move { util::blocking(cancel, move || read_kubeconfig_at(&path)).await }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(
        view: K8sView,
        filter: &str,
        port_mapping: Option<PortMapping>,
        overview: bool,
    ) -> K8sQuery {
        K8sQuery {
            view,
            filter: filter.to_owned(),
            port_mapping,
            overview,
        }
    }

    fn sample_kubeconfig() -> &'static str {
        r#"
apiVersion: v1
kind: Config
clusters:
- cluster:
    server: https://prod.example.com
  name: prod-cluster
- name: dev-cluster
  cluster:
    server: https://dev.example.com
contexts:
# active workload
- context:
    cluster: prod-cluster
    namespace: "payments"
    user: prod-user
  name: prod
- name: dev
  context:
    cluster: dev-cluster
    user: dev-user
- name: quoted
  context: {cluster: edge-cluster, namespace: 'edge-ns', user: edge}
current-context: prod
users:
- name: prod-user
  user:
    token: secret
"#
    }

    fn sample_pods() -> &'static str {
        r#"{
          "items": [
            {
              "metadata": {"name": "nginx", "namespace": "default"},
              "spec": {"containers": [{"name": "nginx", "ports": [{"containerPort": 80}]}]},
              "status": {
                "phase": "Running",
                "podIP": "10.1.0.8",
                "containerStatuses": [{
                  "name": "nginx",
                  "ready": true,
                  "restartCount": 3,
                  "state": {"running": {"startedAt": "2024-01-01T00:00:00Z"}}
                }]
              }
            },
            {
              "metadata": {"name": "broken", "namespace": "default"},
              "spec": {"containers": [{"name": "app"}]},
              "status": {
                "phase": "Running",
                "containerStatuses": [{
                  "ready": false,
                  "restartCount": 5,
                  "state": {"waiting": {"reason": "CrashLoopBackOff"}}
                }]
              }
            },
            {
              "metadata": {"name": "wait", "namespace": "jobs"},
              "spec": {"containers": [{"name": "job"}, {"name": "sidecar"}]},
              "status": {"phase": "Pending"}
            },
            {
              "metadata": {"name": "postgres-0", "namespace": "data"},
              "spec": {"containers": [{"name": "postgres", "ports": [{"containerPort": 5432}]}]},
              "status": {
                "phase": "Running",
                "podIP": "10.1.0.9",
                "containerStatuses": [{
                  "ready": true,
                  "restartCount": 0,
                  "state": {"running": {}}
                }]
              }
            }
          ]
        }"#
    }

    fn sample_services() -> &'static str {
        r#"{
          "items": [
            {
              "metadata": {"name": "api-gateway", "namespace": "edge"},
              "spec": {"ports": [
                {"name": "http", "port": 80, "targetPort": 8080, "protocol": "TCP"},
                {"name": "https", "port": 443, "targetPort": 8443}
              ]}
            },
            {
              "metadata": {"name": "postgres", "namespace": "data"},
              "spec": {"ports": [{"port": 5432, "targetPort": 5432}]}
            }
          ]
        }"#
    }

    fn owned(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn metadata_matches_kubernetes_plugin_contract() {
        assert_eq!(META.id, "k8s-manager");
        assert_eq!(META.name, "Kubernetes");
        assert_eq!(
            META.description,
            "Switch contexts & namespaces, exec into pods, and port-forward"
        );
        assert_eq!(META.trigger, "k8s");
        assert_eq!(META.icon_key, "terminal");
        assert_eq!(META.accent_hex, "#326CE5");
        assert_eq!(META.category, "Developer");
        assert_eq!(
            META.placeholder,
            "Pods, `ctx` contexts, `ns` namespaces, or `pf` port-forward"
        );
        assert_eq!(META.debounce_ms, 120);
        assert_eq!(NS_CACHE_TTL, Duration::from_secs(15));
        assert!(cache_is_fresh(Duration::from_secs(14)));
        assert!(!cache_is_fresh(Duration::from_secs(15)));
    }

    #[test]
    fn parses_multi_context_kubeconfig_without_cluster_or_user_entries() {
        let parsed = parse_kubeconfig(sample_kubeconfig());
        assert_eq!(parsed.current_context, "prod");
        assert_eq!(parsed.contexts.len(), 3);
        assert_eq!(parsed.contexts[0].name, "prod");
        assert_eq!(parsed.contexts[0].cluster, "prod-cluster");
        assert_eq!(parsed.contexts[0].namespace, "payments");
        assert_eq!(parsed.contexts[1].name, "dev");
        assert_eq!(parsed.contexts[1].cluster, "dev-cluster");
        assert_eq!(parsed.contexts[1].namespace, "default");
        assert_eq!(parsed.contexts[2].name, "quoted");
        assert_eq!(parsed.contexts[2].cluster, "edge-cluster");
        assert_eq!(parsed.contexts[2].namespace, "edge-ns");
        assert!(parsed.contexts.iter().all(|ctx| ctx.name != "prod-user"));
        assert!(
            parsed
                .contexts
                .iter()
                .all(|ctx| ctx.name != "prod-cluster" && ctx.name != "dev-cluster")
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config");
        std::fs::write(
            &path,
            "current-context: demo\ncontexts:\n- name: demo\n  context:\n    cluster: demo-cluster\n",
        )
        .unwrap();
        let loaded = read_kubeconfig_at(&path);
        assert!(loaded.found);
        assert_eq!(loaded.current_context, "demo");
        assert_eq!(loaded.contexts[0].cluster, "demo-cluster");
        assert_eq!(loaded.contexts[0].namespace, "default");
        let missing = read_kubeconfig_at(Path::new("/this/kubeconfig/does/not/exist/spark-k8s"));
        assert!(!missing.found);
        assert!(missing.contexts.is_empty());
    }

    #[test]
    fn parses_pods_services_and_remaps_privileged_ports() {
        let pods = parse_pod_list(sample_pods()).unwrap();
        assert_eq!(pods.len(), 4);
        let nginx = pods.iter().find(|pod| pod.name == "nginx").unwrap();
        assert_eq!(nginx.status, "Running");
        assert_eq!(nginx.ready, "1/1");
        assert_eq!(nginx.restarts, 3);
        assert_eq!(nginx.ip, "10.1.0.8");
        assert_eq!(nginx.ports, vec![80]);
        let broken = pods.iter().find(|pod| pod.name == "broken").unwrap();
        assert_eq!(broken.status, "CrashLoopBackOff");
        assert_eq!(broken.ready, "0/1");
        assert_eq!(broken.restarts, 5);
        let pending = pods.iter().find(|pod| pod.name == "wait").unwrap();
        assert_eq!(pending.status, "Pending");
        assert_eq!(pending.ready, "0/2");
        assert_eq!(pending.restarts, 0);
        assert!(pending.ip.is_empty());

        let services = parse_service_list(sample_services()).unwrap();
        assert_eq!(services[0].name, "api-gateway");
        assert_eq!(services[0].ports, vec![80, 443]);
        assert_eq!(services[1].ports, vec![5432]);
        assert_eq!(
            default_port_mapping(80),
            PortMapping {
                local: 8080,
                remote: 80
            }
        );
        assert_eq!(
            default_port_mapping(443),
            PortMapping {
                local: 8443,
                remote: 443
            }
        );
        assert_eq!(
            default_port_mapping(5432),
            PortMapping {
                local: 5432,
                remote: 5432
            }
        );
        assert_eq!(default_port_mapping(1023).local, 9023);
        assert_eq!(default_port_mapping(1024).local, 1024);

        let targets = collect_forward_targets(&services, &pods, None);
        assert!(targets.iter().any(|target| {
            target.kind == "svc"
                && target.name == "api-gateway"
                && target.mapping
                    == PortMapping {
                        local: 8080,
                        remote: 80,
                    }
        }));
        assert!(targets.iter().any(|target| {
            target.mapping
                == PortMapping {
                    local: 8443,
                    remote: 443,
                }
        }));
        assert!(targets.iter().any(|target| {
            target.kind == "pod"
                && target.name == "postgres-0"
                && target.mapping
                    == PortMapping {
                        local: 5432,
                        remote: 5432,
                    }
        }));
        assert!(targets.iter().all(|target| target.name != "broken"));
        assert!(targets.iter().all(|target| target.name != "wait"));

        let explicit = collect_forward_targets(
            &services,
            &pods,
            Some(PortMapping {
                local: 9090,
                remote: 80,
            }),
        );
        assert!(explicit.iter().all(|target| target.mapping
            == PortMapping {
                local: 9090,
                remote: 80,
            }));
        assert_eq!(explicit.len(), 4);

        let rows = items_from_forward_targets(&targets, "api");
        let gateway = rows
            .iter()
            .find(|item| item.title == "svc/api-gateway · 8080:80")
            .unwrap();
        assert!(gateway.secondary_actions.iter().any(|action| {
            action.label == "Copy Port-Forward Command"
                && matches!(
                    &action.action,
                    ItemAction::CopyText { text } if text == "kubectl port-forward svc/api-gateway 8080:80"
                )
        }));
        assert!(gateway.secondary_actions.iter().any(|action| {
            action.label == "Open http://127.0.0.1:8080"
                && matches!(&action.action, ItemAction::OpenUrl { url } if url == "http://127.0.0.1:8080")
        }));
        match &gateway.primary_action {
            ItemAction::ExecutePlugin {
                plugin_id,
                action_id,
                payload,
            } => {
                assert_eq!(plugin_id, "k8s-manager");
                assert_eq!(action_id, "port-forward");
                let parsed: ForwardPayload = serde_json::from_str(payload).unwrap();
                assert_eq!(parsed.target, "svc/api-gateway");
                assert_eq!(parsed.local, 8080);
                assert_eq!(parsed.remote, 80);
            }
            other => panic!("expected port-forward action, got {other:?}"),
        }
    }

    #[test]
    fn parses_k8s_queries_for_each_subview() {
        assert_eq!(parse_k8s_query(""), query(K8sView::Pods, "", None, true));
        assert_eq!(
            parse_k8s_query("ctx prod"),
            query(K8sView::Contexts, "prod", None, false)
        );
        assert_eq!(
            parse_k8s_query("ns kube"),
            query(K8sView::Namespaces, "kube", None, false)
        );
        assert_eq!(
            parse_k8s_query("pf api 9090:80"),
            query(
                K8sView::PortForward,
                "api",
                Some(PortMapping {
                    local: 9090,
                    remote: 80,
                }),
                false,
            )
        );
        assert_eq!(
            parse_k8s_query("nginx"),
            query(K8sView::Pods, "nginx", None, false)
        );
        assert_eq!(parse_k8s_query("context Prod").view, K8sView::Contexts);
        assert_eq!(parse_k8s_query("namespace kube").filter, "kube");
        assert_eq!(parse_k8s_query("port api").view, K8sView::PortForward);
        assert_eq!(parse_k8s_query("forward api").filter, "api");
        assert_eq!(parse_k8s_query("pod nginx").filter, "nginx");
        assert!(!parse_k8s_query("pod nginx").overview);
        assert_eq!(parse_k8s_query("端口转发").view, K8sView::PortForward);
        assert_eq!(parse_k8s_query("命名空间").view, K8sView::Namespaces);
        assert!(parse_k8s_query("k8s").overview);
        assert!(parse_k8s_query("pf api 9090:80;rm").port_mapping.is_none());
    }

    #[test]
    fn rejects_shell_metacharacters_in_identifiers() {
        for token in [
            "prod",
            "kube-system",
            "svc/api-gateway",
            "pod/postgres-0",
            "9090:80",
            "user@cluster",
            "edge.local_1",
        ] {
            assert!(is_safe_k8s_token(token), "{token}");
        }
        for token in [
            "",
            "-prod",
            "foo;rm",
            "foo|bar",
            "foo&bar",
            "$(id)",
            "`id`",
            "foo bar",
            "foo'bar",
            "foo\"bar",
            "foo\nbar",
            "foo\\bar",
            "foo$(rm)",
            "ns*",
            "a&&b",
            "name>file",
        ] {
            assert!(!is_safe_k8s_token(token), "{token}");
        }
        assert!(build_exec_args("nginx").is_ok());
        assert!(build_exec_args("bad;rm").is_err());
        assert!(build_exec_args("-nginx").is_err());
        assert!(build_logs_args("web`id`").is_err());
        let forward = build_forward_args(&ForwardPayload {
            target: "svc/api".to_owned(),
            local: 8080,
            remote: 80,
        })
        .unwrap();
        assert_eq!(
            forward,
            owned(&["kubectl", "port-forward", "svc/api", "8080:80"])
        );
        assert!(
            build_forward_args(&ForwardPayload {
                target: "svc/api;x".to_owned(),
                local: 8080,
                remote: 80,
            })
            .is_err()
        );
        assert!(
            build_forward_args(&ForwardPayload {
                target: "svc/api".to_owned(),
                local: 0,
                remote: 80,
            })
            .is_err()
        );
        assert!(validate_terminal_argv(&build_exec_args("nginx").unwrap()).is_ok());
        assert!(validate_terminal_argv(&owned(&["kubectl", "exec", "bad;rm"])).is_err());
        assert!(validate_terminal_argv(&owned(&["bash", "-c", "kubectl"])).is_err());

        let safe = get_json_args("pods", Some("payments"));
        assert_eq!(
            safe,
            owned(&["get", "pods", "-n", "payments", "-o", "json"])
        );
        let unsafe_namespace = get_json_args("pods", Some("bad;ns"));
        assert!(unsafe_namespace.iter().all(|arg| !arg.contains(';')));
        assert!(!unsafe_namespace.iter().any(|arg| arg == "-n"));
        let namespaces = namespace_args();
        assert_eq!(namespaces[0], "get");
        assert_eq!(namespaces[1], "namespaces");
        assert!(namespaces.iter().any(|arg| arg.contains("jsonpath")));
        assert!(namespaces.iter().all(|arg| !arg.contains(';')));
    }

    #[test]
    fn matches_global_kubernetes_keywords_only() {
        for query in [
            "k8s",
            "kube",
            "kubectl",
            "kubernetes",
            "k8s ctx",
            "k8s ns",
            "k8s pf",
            "端口转发",
            "命名空间",
            "  Kubernetes  ",
            "K8S CTX",
            "  命名空间  ",
        ] {
            assert!(matches_global_query(query), "{query}");
        }
        for query in [
            "",
            "k8",
            "k8sctx",
            "k8s pods",
            "k8s context",
            "kubectl get pods",
            "my kubernetes cluster",
            "docker",
            "ns",
            "端口",
            "命名",
            "命名空间切换",
            "not k8s",
        ] {
            assert!(!matches_global_query(query), "{query}");
        }
    }

    #[test]
    fn context_namespace_and_pod_rows_expose_safe_actions() {
        let parsed = parse_kubeconfig(sample_kubeconfig());
        let contexts = items_from_contexts(&parsed.contexts, &parsed.current_context, "prod");
        let active = contexts.iter().find(|item| item.title == "prod").unwrap();
        assert_eq!(active.badge.as_deref(), Some(ACTIVE_BADGE));
        assert_eq!(active.subtitle, "prod-cluster · payments");
        assert!(
            active
                .secondary_actions
                .iter()
                .any(|action| action.label == "Copy Context Name")
        );
        match &active.primary_action {
            ItemAction::ExecutePlugin {
                action_id, payload, ..
            } => {
                assert_eq!(action_id, "use-context");
                assert!(payload.contains("prod"));
            }
            other => panic!("expected context switch, got {other:?}"),
        }
        let unsafe_items = items_from_contexts(
            &[KubeContext {
                name: "bad;rm".to_owned(),
                cluster: "c".to_owned(),
                namespace: "default".to_owned(),
            }],
            "",
            "",
        );
        assert!(matches!(
            unsafe_items[0].primary_action,
            ItemAction::CopyText { .. }
        ));

        let namespaces = items_from_namespaces(
            &[
                "default".to_owned(),
                "kube-system".to_owned(),
                "payments".to_owned(),
            ],
            "payments",
            "",
        );
        let current = namespaces
            .iter()
            .find(|item| item.title == "payments")
            .unwrap();
        assert_eq!(current.badge.as_deref(), Some(ACTIVE_BADGE));
        assert!(
            current
                .secondary_actions
                .iter()
                .any(|action| action.label == "Copy Namespace")
        );
        assert!(namespaces.iter().any(|item| item.badge.is_none()));

        let pods = parse_pod_list(sample_pods()).unwrap();
        let snapshot = KubeSnapshot {
            path: PathBuf::from("/tmp/kube"),
            found: true,
            current_context: "prod".to_owned(),
            contexts: parsed.contexts,
        };
        let overview = items_from_pods(&snapshot, &pods, "", true);
        assert!(overview.iter().any(|item| {
            matches!(
                &item.primary_action,
                ItemAction::CompleteQuery { query } if query == "k8s ctx "
            ) && item.title == "Context: prod"
        }));
        assert!(overview.iter().any(|item| {
            matches!(
                &item.primary_action,
                ItemAction::CompleteQuery { query } if query == "k8s ns "
            ) && item.title == "Namespace: payments"
        }));
        assert!(overview.iter().any(|item| {
            matches!(
                &item.primary_action,
                ItemAction::CompleteQuery { query } if query == "k8s pf "
            ) && item.title == "Port Forward…"
        }));
        let nginx = overview.iter().find(|item| item.title == "nginx").unwrap();
        assert_eq!(nginx.badge.as_deref(), Some("Running"));
        assert_eq!(nginx.subtitle, "Running · 1/1 · 3 restarts · 10.1.0.8");
        let preview = nginx.preview_text.as_deref().unwrap();
        assert!(preview.contains("**nginx**"));
        assert!(preview.contains("Status: Running"));
        assert!(preview.contains("Ready: 1/1"));
        assert!(preview.contains("Restarts: 3"));
        assert!(preview.contains("Pod IP: 10.1.0.8"));
        assert!(preview.contains("kubectl exec -it nginx -- sh"));
        assert!(
            nginx
                .secondary_actions
                .iter()
                .any(|action| action.label == "Stream Logs")
        );
        assert!(
            nginx
                .secondary_actions
                .iter()
                .any(|action| action.label == "Port Forward Pod")
        );
        assert!(
            nginx
                .secondary_actions
                .iter()
                .any(|action| action.label == "Copy Pod Name")
        );
        let filtered = items_from_pods(&snapshot, &pods, "nginx", false);
        assert!(filtered.iter().all(|item| item.id != "k8s:nav:context"));
        assert_eq!(filtered.len(), 1);

        let context_outcome = switched_context_outcome("prod");
        assert!(!context_outcome.close_launcher);
        assert_eq!(
            context_outcome.toast.as_deref(),
            Some("Switched k8s context to prod")
        );
        let namespace_outcome = switched_namespace_outcome("kube-system");
        assert!(!namespace_outcome.close_launcher);
        assert_eq!(
            namespace_outcome.toast.as_deref(),
            Some("Switched namespace to kube-system")
        );
        let forward_outcome = port_forward_outcome("svc/api", 8080);
        assert!(forward_outcome.close_launcher);
        assert_eq!(
            forward_outcome.toast.as_deref(),
            Some("Port-forwarding svc/api → localhost:8080")
        );
        assert_eq!(
            forward_outcome.copy_text.as_deref(),
            Some("http://127.0.0.1:8080")
        );
    }

    #[test]
    fn terminal_launch_is_cross_platform_and_quotes_safely() {
        let argv = owned(&["kubectl", "exec", "-it", "nginx", "--", "sh"]);
        let macos = terminal_shell_command(HostOs::Macos, Some("kitty"), true, true, &argv);
        assert_eq!(macos.program, "osascript");
        assert_eq!(macos.args[0], "-e");
        assert!(macos.args[1].contains("tell application \"Terminal\" to do script"));
        assert!(macos.args[1].contains("kubectl exec -it nginx -- sh"));
        assert!(!macos.args[1].contains(';'));

        let kitty = terminal_shell_command(HostOs::Linux, Some("kitty"), true, false, &argv);
        assert_eq!(kitty.program, "kitty");
        assert_eq!(kitty.args[0], "-e");
        assert_eq!(kitty.args[1], "kubectl");
        assert_eq!(kitty.args.last().map(String::as_str), Some("sh"));

        let gnome = terminal_shell_command(HostOs::Linux, None, true, false, &argv);
        assert_eq!(gnome.program, "gnome-terminal");
        assert_eq!(gnome.args[0], "--");

        let gnome_path = terminal_shell_command(
            HostOs::Linux,
            Some("/usr/bin/gnome-terminal"),
            false,
            false,
            &argv,
        );
        assert_eq!(gnome_path.program, "/usr/bin/gnome-terminal");
        assert_eq!(gnome_path.args[0], "--");

        let xterm = terminal_shell_command(HostOs::Linux, Some("   "), false, false, &argv);
        assert_eq!(xterm.program, "xterm");
        assert_eq!(xterm.args[0], "-e");

        let wt = terminal_shell_command(HostOs::Windows, None, false, true, &argv);
        assert_eq!(wt.program, "wt");
        assert_eq!(
            wt.args
                .iter()
                .take(4)
                .map(String::as_str)
                .collect::<Vec<_>>(),
            vec!["-w", "0", "new-tab", "--"]
        );
        assert!(wt.args.iter().any(|arg| arg == "nginx"));

        let cmd = terminal_shell_command(HostOs::Windows, None, false, false, &argv);
        assert_eq!(cmd.program, "cmd");
        assert_eq!(cmd.args[0], "/k");
        assert!(cmd.args.iter().any(|arg| arg == "nginx"));
        assert!(cmd.args.iter().all(|arg| !arg.contains(';')));

        assert_eq!(escape_applescript("say \"hi\""), "say \\\"hi\\\"");
        assert_eq!(escape_applescript("a\\b"), "a\\\\b");
        assert_eq!(escape_applescript("a\nb"), "a b");
        assert_eq!(program_name("C:/Windows/System32/cmd.exe"), "cmd");
        let paths = split_kubeconfig_list("/a/config:/b/config", ':');
        assert_eq!(paths.len(), 2);
        let windows = split_kubeconfig_list(r"C:\kube;D:\other", ';');
        assert_eq!(windows.len(), 2);
    }

    #[test]
    fn namespace_lines_strip_prefixes_and_drop_unsafe_names() {
        let names = parse_namespace_lines(
            "default\nkube-system\nnamespace/kube-public\nnamespace/not a name\nbad;name\n-kube\nkube-system\n",
        );
        assert_eq!(
            names,
            vec![
                "default".to_owned(),
                "kube-public".to_owned(),
                "kube-system".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn execute_rejects_cancelled_unsafe_and_unknown_actions() {
        let plugin = K8sManagerPlugin::new();
        assert_eq!(plugin.meta().id, META.id);
        let cancel = CancellationToken::new();
        cancel.cancel();
        let ctx = QueryContext {
            generation: 1,
            raw_query: "k8s".to_owned(),
            trigger: Some("k8s".to_owned()),
            terms: String::new(),
            limit: 20,
        };
        assert!(plugin.query(&ctx, &cancel).await.is_empty());
        let err = plugin
            .execute("use-context", r#"{"name":"prod"}"#, &cancel)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("cancelled"), "{err}");

        let live = CancellationToken::new();
        for (action, payload) in [
            ("use-context", r#"{"name":"prod;rm"}"#),
            ("set-namespace", r#"{"name":"kube-system && true"}"#),
            ("exec", r#"{"pod":"web$(id)"}"#),
            ("logs", r#"{"pod":"web`id`"}"#),
            (
                "port-forward",
                r#"{"target":"svc/api|cat","local":8080,"remote":80}"#,
            ),
        ] {
            let err = plugin.execute(action, payload, &live).await.unwrap_err();
            assert!(err.to_string().contains("invalid"), "{action}: {err}");
        }
        let err = plugin
            .execute(
                "port-forward",
                r#"{"target":"svc/api","local":0,"remote":80}"#,
                &live,
            )
            .await
            .unwrap_err();
        assert!(err.to_string().contains("invalid"), "{err}");
        let err = plugin.execute("explode", "{}", &live).await.unwrap_err();
        assert!(err.to_string().contains("unsupported"), "{err}");
        let err = plugin
            .execute("use-context", "prod", &live)
            .await
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("invalid kubernetes action payload"),
            "{err}"
        );
    }
}
