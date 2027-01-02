//! GUI-free domain engine for Draki Spark.

pub mod ai;
pub mod apps;
pub mod bdd_fixture;
pub mod calculator;
pub mod clipboard;
pub mod context_provider;
pub mod context_rank;
pub mod engine;
pub mod file_buffer;
pub mod files;
pub mod history;
pub mod hotkey_setup;
pub mod i18n;
pub mod model;
pub mod notes;
pub mod ocr;
pub mod permissions;
mod pinyin;
pub mod preferences;
pub mod stores;
pub mod system;
pub mod web_search;
pub mod webdav_sync;

pub use clipboard::ClipboardStore;
pub use context_provider::{
    ActiveContext, ContextProvider, ContextProviderRegistry, FrontmostAppRef,
};
pub use context_rank::{
    PluginHotkeyBinding, PluginHotkeyStore, SummonContext, build_lazy_empty_state_items,
    detect_summon_context, is_text_input_role, rank_items_smart,
};
pub use engine::SparkEngine;
pub use files::{
    FilePreview, PreviewDirEntry, clear_search_cache, detect_language, preview_path,
    preview_path_async, preview_path_page, preview_path_page_async,
};
pub use history::{
    AutosuggestEngine, AutosuggestMatch, HistoryMatchKind, HistoryNavigator, HistorySearchHit,
    QueryHistoryConfig, QueryHistoryEntry, QueryHistoryStore, search_history,
};
pub use hotkey_setup::{HotkeySetupManager, HotkeyStrategy, SpotlightConflictStatus};
pub use model::{
    AsyncClose, AsyncPluginProvider, ControlChoice, DummyPluginProvider, ItemAction, ItemControl,
    ItemKind, NamedAction, PluginActionOutcome, PluginTriggerMeta, QueryContext, QueryResponse,
    SearchItem, TaskScope, TriggerBadge, TriggerKind,
};
pub use permissions::{
    OsPermissionCard, OsPermissionStatus, PermissionState, invalidate_os_permission_cache,
    list_os_permissions, missing_from_statuses, missing_required_os_permissions,
    permission_guidance_item, probe_os_permissions_with_consumers, request_os_permission,
};
pub use preferences::{
    AppPreferences, detect_system_locale, is_zh_display_locale, normalize_locale,
    set_display_locale,
};
pub use spark_preview::{
    PreviewPlatform, PreviewProvider, PreviewProviderMeta, PreviewProviderStatus, PreviewRegistry,
};
pub use webdav_sync::{
    ConfigSnapshot, ConnectionReport, SYNCABLE_CONFIG_FILES, SyncOutcome, WebDavClient,
    WebDavConfig, apply_snapshot_to_local, collect_local_snapshot, pull_and_record,
    push_and_record,
};

pub use stores::{
    MarkEntry, MarkKind, MarkStore, QuicklinkEntry, QuicklinkStore, SnippetEntry,
    SnippetImportReport, SnippetImportSource, SnippetPlaceholder, SnippetStore,
    discover_vscode_snippet_sources, has_snippet_placeholders, import_vscode_snippets,
    parse_snippet_placeholders, parse_vscode_snippets_jsonc, render_snippet_with_values,
};
