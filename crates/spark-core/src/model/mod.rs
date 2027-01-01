//! Shared pure-data domain models, structured-concurrency `TaskScope`, and async plugin traits.

mod items;
mod plugin;
mod task;

pub use items::{
    ControlChoice, ItemAction, ItemControl, ItemKind, NamedAction, QueryContext, QueryResponse,
    SearchItem, TriggerBadge, TriggerKind,
};
pub use plugin::{
    AsyncPluginProvider, DummyPluginProvider, PluginActionOutcome, PluginTriggerMeta,
};
pub use task::{AsyncClose, TaskScope};
