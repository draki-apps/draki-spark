//! Shared listing rows, query modes, and validated action plans.

pub(crate) const CONTAINER_FORMAT: &str =
    "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Ports}}";
pub(crate) const IMAGE_FORMAT: &str =
    "{{.ID}}\t{{.Repository}}\t{{.Tag}}\t{{.Size}}\t{{.CreatedSince}}";
pub(crate) const GLOBAL_QUERIES: &[&str] = &[
    "docker",
    "容器",
    "镜像",
    "docker ps",
    "docker img",
    "orbstack",
    "podman",
];
pub(crate) const RUNNING_SCORE: i64 = 3_000_000;
pub(crate) const PAUSED_SCORE: i64 = 2_000_000;
pub(crate) const EXITED_SCORE: i64 = 1_000_000;
pub(crate) const IMAGE_SCORE: i64 = 1_000_000;
pub(crate) const LIST_TIMEOUT_MS: u64 = 8_000;
pub(crate) const MUTATION_TIMEOUT_MS: u64 = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DockerView {
    Containers,
    Images,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DockerQuery {
    pub view: DockerView,
    pub filter: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContainerRow {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImageRow {
    pub id: String,
    pub repository: String,
    pub tag: String,
    pub size: String,
    pub created: String,
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActionPlan {
    pub close_launcher: bool,
    pub toast: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MacTerminal {
    TerminalApp,
}

pub(crate) fn host_os_from_name(name: &str) -> HostOs {
    match name.trim().to_ascii_lowercase().as_str() {
        "macos" | "darwin" | "mac" => HostOs::Macos,
        "windows" | "win32" => HostOs::Windows,
        _ => HostOs::Linux,
    }
}

pub(crate) fn parse_docker_query(text: &str) -> DockerQuery {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return DockerQuery {
            view: DockerView::Containers,
            filter: String::new(),
        };
    }
    let (head, rest) = split_head(trimmed);
    match head.to_ascii_lowercase().as_str() {
        "ps" => DockerQuery {
            view: DockerView::Containers,
            filter: rest.trim().to_owned(),
        },
        "img" | "image" | "images" => DockerQuery {
            view: DockerView::Images,
            filter: rest.trim().to_owned(),
        },
        _ => DockerQuery {
            view: DockerView::Containers,
            filter: trimmed.to_owned(),
        },
    }
}

pub(crate) fn matches_global_query(query: &str) -> bool {
    let normalized = normalize_global(query);
    !normalized.is_empty()
        && GLOBAL_QUERIES
            .iter()
            .any(|candidate| *candidate == normalized)
}

pub(crate) fn global_docker_query(text: &str) -> DockerQuery {
    let normalized = normalize_global(text);
    let view = if normalized == "镜像" || normalized == "docker img" {
        DockerView::Images
    } else {
        DockerView::Containers
    };
    DockerQuery {
        view,
        filter: String::new(),
    }
}

pub(crate) fn query_from_context(
    trigger: Option<&str>,
    terms: &str,
    raw_query: &str,
) -> DockerQuery {
    let text = search_text(trigger, terms, raw_query);
    if trigger
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_none()
        && matches_global_query(text)
    {
        return global_docker_query(text);
    }
    parse_docker_query(text)
}

fn search_text<'a>(trigger: Option<&str>, terms: &'a str, raw_query: &'a str) -> &'a str {
    if trigger
        .map(str::trim)
        .is_some_and(|value| !value.is_empty())
    {
        return terms.trim();
    }
    let terms = terms.trim();
    if terms.is_empty() {
        raw_query.trim()
    } else {
        terms
    }
}

fn normalize_global(query: &str) -> String {
    let mut out = String::with_capacity(query.len());
    for word in query.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for ch in word.chars() {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn split_head(text: &str) -> (&str, &str) {
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}

pub(crate) fn plan_action(action_id: &str, target: &str) -> Result<ActionPlan, String> {
    let interactive = matches!(action_id, "exec" | "logs" | "run-image");
    let image_target = matches!(action_id, "run-image" | "rmi");
    if image_target {
        if !is_image_reference(target) {
            return Err("invalid image reference".to_owned());
        }
    } else if !is_container_target(target) {
        return Err("invalid container id".to_owned());
    }
    let (toast, args) = match action_id {
        "exec" => (
            format!("Opened shell in {target}"),
            vec!["exec", "-it", target, "sh"],
        ),
        "logs" => (
            format!("Streaming logs for {target}"),
            vec!["logs", "-f", target],
        ),
        "run-image" => (
            format!("Running {target}"),
            vec!["run", "--rm", "-it", target, "sh"],
        ),
        "start" => (format!("Started container {target}"), vec!["start", target]),
        "stop" => (format!("Stopped container {target}"), vec!["stop", target]),
        "restart" => (
            format!("Restarted container {target}"),
            vec!["restart", target],
        ),
        "rm" => (format!("Removed container {target}"), vec!["rm", target]),
        "rm-force" => (
            format!("Force removed container {target}"),
            vec!["rm", "-f", target],
        ),
        "rmi" => (format!("Removed image {target}"), vec!["rmi", target]),
        other => return Err(format!("unsupported docker action `{other}`")),
    };
    Ok(ActionPlan {
        close_launcher: interactive,
        toast,
        args: args.into_iter().map(str::to_owned).collect(),
    })
}

pub(crate) fn is_container_target(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
}

pub(crate) fn is_image_reference(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('-')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '/' | ':' | '@' | '-'))
}

pub(crate) fn is_named(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && trimmed != "<none>"
}

pub(crate) fn short_id(id: &str) -> String {
    normalize_image_id(id).chars().take(12).collect()
}

pub(crate) fn normalize_image_id(id: &str) -> String {
    id.trim()
        .strip_prefix("sha256:")
        .unwrap_or(id.trim())
        .to_owned()
}

pub(crate) fn image_reference(id: &str, repository: &str, tag: &str) -> Option<String> {
    if !is_named(repository) {
        return None;
    }
    if is_named(tag) {
        let reference = format!("{repository}:{tag}");
        return is_image_reference(&reference).then_some(reference);
    }
    let reference = normalize_image_id(id);
    is_image_reference(&reference).then_some(reference)
}

pub(crate) fn is_port(value: &str) -> bool {
    !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit())
}

pub(crate) fn mapped_port_summary(raw: &str) -> String {
    let mut seen = Vec::new();
    for part in raw.split(',') {
        let Some((host_side, container_side)) = part.trim().split_once("->") else {
            continue;
        };
        let Some(host_port) = host_side.rsplit(':').next().map(str::trim) else {
            continue;
        };
        let container_port = container_side.split('/').next().unwrap_or("").trim();
        if !is_port(host_port) || !is_port(container_port) {
            continue;
        }
        let summary = format!(":{host_port}→{container_port}");
        if !seen.iter().any(|existing| existing == &summary) {
            seen.push(summary);
        }
    }
    seen.join(", ")
}

pub(crate) fn sanitize_display(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut pending_space = false;
    for ch in value.chars() {
        if ch.is_control() || ch.is_whitespace() || matches!(ch, '\u{2028}' | '\u{2029}') {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(ch);
    }
    out
}

pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let keep = max_chars.saturating_sub(1);
    let mut keep_byte = 0_usize;
    for (idx, (byte_idx, _)) in text.char_indices().enumerate() {
        if idx == keep {
            keep_byte = byte_idx;
        }
        if idx == max_chars {
            let prefix = text.get(..keep_byte).unwrap_or("");
            let mut out = String::with_capacity(prefix.len() + '…'.len_utf8());
            out.push_str(prefix);
            out.push('…');
            return out;
        }
    }
    text.to_owned()
}
