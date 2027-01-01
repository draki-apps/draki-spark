//! Result rows for contexts, namespaces, pods, and port-forward targets.

mod forward;
pub(crate) mod guides;
mod pods;
pub(crate) mod rows;

pub(crate) use forward::{
    collect_forward_targets, finish_forward_items as finish_forward, forward_empty_hint,
    items_from_forward_targets,
};
pub(crate) use guides::{
    guide_item, json_guide, kubectl_error_item, missing_config_item, truncate_chars,
    unreachable_item,
};
pub(crate) use rows::{
    context_view, items_from_namespaces, items_from_pods, limit_items, with_overview,
};
pub(crate) use spark_plugin_guest::ResultItem;
