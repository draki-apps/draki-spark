use spark_plugin_guest::{ActionKind, ItemAction, ResultItem, Scorer, item_action};

use super::guides::{empty_contexts_item, missing_config_item, no_match_item, refresh_action};
use crate::model::{
    ACTIVE_BADGE, ACTIVE_SCORE, KubeContext, KubeSnapshot, NAV_SCORE, PodRecord, ROW_SCORE,
};
use crate::parse::is_safe_k8s_token;

pub(crate) fn context_view(snapshot: &KubeSnapshot, filter: &str) -> Vec<ResultItem> {
    if !snapshot.found {
        return vec![missing_config_item(&snapshot.display_path)];
    }
    if snapshot.contexts.is_empty() {
        return vec![empty_contexts_item(&snapshot.display_path)];
    }
    items_from_contexts(&snapshot.contexts, &snapshot.current_context, filter)
}

pub(crate) fn with_overview(
    snapshot: &KubeSnapshot,
    overview: bool,
    item: ResultItem,
) -> Vec<ResultItem> {
    let mut items = if overview {
        navigation_items(snapshot)
    } else {
        Vec::new()
    };
    items.push(item);
    sort_items(&mut items);
    items
}

pub(crate) fn navigation_items(snapshot: &KubeSnapshot) -> Vec<ResultItem> {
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
            item_action(
                "nav-ctx",
                "Contexts",
                "Tab",
                ActionKind::CompleteQuery,
                "k8s ctx ",
            ),
            Vec::new(),
        ),
        plugin_item(
            "k8s:nav:namespace",
            format!("Namespace: {namespace}"),
            "Switch namespace",
            None,
            None,
            NAV_SCORE,
            item_action(
                "nav-ns",
                "Namespaces",
                "Tab",
                ActionKind::CompleteQuery,
                "k8s ns ",
            ),
            Vec::new(),
        ),
        plugin_item(
            "k8s:nav:port-forward",
            "Port Forward…",
            "Services and running pods",
            None,
            None,
            NAV_SCORE,
            item_action(
                "nav-pf",
                "Port Forward",
                "Tab",
                ActionKind::CompleteQuery,
                "k8s pf ",
            ),
            Vec::new(),
        ),
    ]
}

pub(crate) fn items_from_contexts(
    contexts: &[KubeContext],
    current: &str,
    filter: &str,
) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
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
        let payload = serde_json::json!({ "name": ctx.name }).to_string();
        let primary = if is_safe_k8s_token(&ctx.name) {
            item_action(
                "use-context",
                "Use Context",
                "↩",
                ActionKind::PluginExecute,
                payload,
            )
        } else {
            item_action(
                "copy-context",
                "Copy Context Name",
                "",
                ActionKind::CopyText,
                ctx.name.clone(),
            )
        };
        items.push(plugin_item(
            format!("k8s:ctx:{}", ctx.name),
            ctx.name.clone(),
            context_subtitle(ctx),
            None,
            active.then(|| ACTIVE_BADGE.to_owned()),
            score,
            primary,
            vec![
                item_action(
                    "copy-context",
                    "Copy Context Name",
                    "⌘C",
                    ActionKind::CopyText,
                    ctx.name.clone(),
                ),
                refresh_action(),
            ],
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
    sort_items(&mut items);
    items
}

pub(crate) fn context_subtitle(ctx: &KubeContext) -> String {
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

pub(crate) fn items_from_namespaces(
    names: &[String],
    current: &str,
    filter: &str,
) -> Vec<ResultItem> {
    let mut scorer = Scorer::new(filter);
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
        let payload = serde_json::json!({ "name": name }).to_string();
        let primary = if is_safe_k8s_token(name) {
            item_action(
                "set-namespace",
                "Use Namespace",
                "↩",
                ActionKind::PluginExecute,
                payload,
            )
        } else {
            item_action(
                "copy-namespace",
                "Copy Namespace",
                "",
                ActionKind::CopyText,
                name.clone(),
            )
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
            vec![
                item_action(
                    "copy-namespace",
                    "Copy Namespace",
                    "⌘C",
                    ActionKind::CopyText,
                    name.clone(),
                ),
                refresh_action(),
            ],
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
    sort_items(&mut items);
    items
}

pub(crate) fn items_from_pods(
    snapshot: &KubeSnapshot,
    pods: &[PodRecord],
    filter: &str,
    overview: bool,
) -> Vec<ResultItem> {
    let mut items = if overview {
        navigation_items(snapshot)
    } else {
        Vec::new()
    };
    let rows = super::pods::pod_row_items(pods, filter);
    let matched = !rows.is_empty();
    items.extend(rows);
    if !matched {
        if overview || filter.is_empty() {
            items.push(no_match_item(
                "k8s:hint:no-pods",
                "No pods in this namespace",
                &snapshot.active_namespace(),
            ));
        } else {
            items.push(no_match_item(
                "k8s:hint:pod-filter",
                "No matching pods",
                filter,
            ));
        }
    }
    sort_items(&mut items);
    items
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plugin_item(
    id: impl Into<String>,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    preview: Option<String>,
    badge: Option<String>,
    score: i64,
    primary: ItemAction,
    secondary: Vec<ItemAction>,
) -> ResultItem {
    ResultItem {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon_key: "terminal".to_owned(),
        badge,
        path: None,
        preview_text: preview,
        autocomplete: None,
        score,
        primary_action: primary,
        secondary_actions: secondary,
        control: None,
    }
}

pub(crate) fn sort_items(items: &mut [ResultItem]) {
    items.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| cmp_ascii_ignore_case(&left.title, &right.title))
            .then_with(|| left.id.cmp(&right.id))
    });
}

fn cmp_ascii_ignore_case(left: &str, right: &str) -> std::cmp::Ordering {
    left.bytes()
        .map(|b| b.to_ascii_lowercase())
        .cmp(right.bytes().map(|b| b.to_ascii_lowercase()))
}

pub(crate) fn limit_items(mut items: Vec<ResultItem>, limit: u32) -> Vec<ResultItem> {
    sort_items(&mut items);
    let cap = if limit == 0 { 50 } else { limit as usize };
    items.truncate(cap);
    items
}
