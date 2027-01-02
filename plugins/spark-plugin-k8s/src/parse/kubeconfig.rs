use crate::model::{ContextDraft, KubeConfigSnapshot, KubeContext};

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
            '#' if !in_single && !in_double => return line.get(..index).unwrap_or(line),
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
    if value.len() >= 2 {
        if let Some(inner) = value.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
            return inner.to_owned();
        }
        if let Some(inner) = value.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            return inner.to_owned();
        }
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
