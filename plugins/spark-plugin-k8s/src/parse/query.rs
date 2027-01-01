use crate::model::{K8sQuery, K8sView, PortMapping};

pub(crate) fn parse_k8s_query(text: &str) -> K8sQuery {
    let effective = canonical_query(text);
    if effective.is_empty() {
        return overview_pods();
    }
    let mut tokens: Vec<&str> = effective.split_whitespace().collect();
    if tokens
        .first()
        .is_some_and(|token| is_launcher_keyword(token))
    {
        tokens.remove(0);
    }
    if tokens.is_empty() {
        return overview_pods();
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
    port_forward_query(rest)
}

fn overview_pods() -> K8sQuery {
    K8sQuery {
        view: K8sView::Pods,
        filter: String::new(),
        port_mapping: None,
        overview: true,
    }
}

fn port_forward_query(rest: &[&str]) -> K8sQuery {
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
        view: K8sView::PortForward,
        filter: filter_parts.join(" "),
        port_mapping,
        overview: false,
    }
}

pub(crate) fn canonical_query(text: &str) -> String {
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

pub(crate) fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_launcher_keyword(token: &str) -> bool {
    matches!(
        token.to_ascii_lowercase().as_str(),
        "k8s" | "kube" | "kubectl" | "kubernetes"
    )
}

pub(crate) fn parse_port_mapping(token: &str) -> Option<PortMapping> {
    let (local, remote) = token.split_once(':')?;
    if remote.contains(':') {
        return None;
    }
    let local = parse_port_token(local)?;
    let remote = parse_port_token(remote)?;
    Some(PortMapping { local, remote })
}

pub(crate) fn parse_port_token(token: &str) -> Option<u16> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let port = token.parse::<u16>().ok()?;
    if port == 0 { None } else { Some(port) }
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

pub(crate) fn require_token(token: &str) -> Result<&str, String> {
    if is_safe_k8s_token(token) {
        Ok(token)
    } else {
        Err("invalid kubernetes identifier".to_owned())
    }
}

pub(crate) fn require_forward_target(target: &str) -> Result<&str, String> {
    let target = require_token(target)?;
    let Some((kind, name)) = target.split_once('/') else {
        return Err("invalid kubernetes identifier".to_owned());
    };
    if !matches!(kind, "svc" | "pod")
        || name.is_empty()
        || name.contains('/')
        || !is_safe_k8s_token(name)
    {
        return Err("invalid kubernetes identifier".to_owned());
    }
    Ok(target)
}

pub(crate) fn matches_global_query(query: &str) -> bool {
    let normalized = collapse_ws(query).to_ascii_lowercase();
    crate::model::GLOBAL_QUERIES
        .iter()
        .any(|candidate| *candidate == normalized)
}
