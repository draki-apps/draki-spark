//! Context-aware summon detection, plugin hotkey bindings, lazy empty-state rows, and smart ranking.
//!
//! Empty-state construction is pure: no filesystem, SQLite, WASM, or process work. The only host
//! probe is [`detect_summon_context`], which is hard-capped at 80ms so opening Spark stays instant.

mod empty_state;
mod focus;
mod hotkey_store;
mod rank;

pub use empty_state::build_lazy_empty_state_items;
pub use focus::{SummonContext, detect_summon_context, is_text_input_role};
pub use hotkey_store::{PluginHotkeyBinding, PluginHotkeyStore};
pub use rank::rank_items_smart;
