//! Race-free host facade for Spark search, unified plugins, clipboard history, and launcher hotkeys.

mod activate;
mod browse;
mod buffer;
mod catalog;
mod clipboard;
mod context_probe;
mod grep_preview;
mod history;
mod launcher;
mod mapping;
mod marks;
mod marks_infer;
mod pasteboard;
mod plugin_actions;
mod preview;
mod runtime;
mod search;
mod summon;
mod surface;
mod triggers;
mod types;

#[path = "../search_debounce.rs"]
mod search_debounce;

#[path = "../settings_host/mod.rs"]
mod settings_host;

#[path = "../notes_host/mod.rs"]
mod notes_host;

pub(in crate::runtime_bridge) use search_debounce::{
    commit_after_debounce, debounce_delay_for_query, supersede_debounce,
};

pub(in crate::runtime_bridge) fn debounce_cancel_token(
    permit: &search_debounce::DebouncePermit,
) -> tokio_util::sync::CancellationToken {
    permit.cancel.clone()
}

pub use crate::plugin_hub::PluginCard;

#[allow(unused_imports)]
pub(crate) use activate::claim_secondary_slot_at;
#[cfg(test)]
pub(crate) use activate::reset_secondary_slot_guard;
pub use activate::{activate_async, activate_control_async, activate_secondary_async, idle_action};
#[cfg(test)]
pub(crate) use browse::{
    launcher_test_guard, stage_explicit_summon_for_test, stage_plain_summon_for_test,
};
#[allow(unused_imports)]
pub use catalog::{
    GITHUB_SECRET_ACCOUNT, GITHUB_SECRET_SERVICE, HostSecretBackend, InMemoryHostSecretBackend,
    OsPermissionView, choose_custom_hotkey, clear_github_token, delete_snippet,
    disable_spotlight_and_bind_cmd_space, dismiss_onboarding, has_github_token,
    list_os_permissions, load_vim_mode, open_keyboard_settings, open_snippets_file,
    plugin_directories, request_os_permission, restore_spotlight_hotkey, save_github_token,
    save_snippet, save_vim_mode, toggle_browser_source, toggle_plugin, toggle_plugin_hotkey,
};
pub use grep_preview::{GrepMatchOptions, load_grep_preview_async, parse_grep_item_id};
#[cfg(test)]
pub(crate) use history::{
    ClearQueryHistoryGuard, record_query_history_at_for_test, test_preferences_path,
};
pub use history::{
    HISTORY_SEARCH_LIMIT, clear_query_history, delete_query_history_entry,
    is_sensitive_history_mode, load_query_history_enabled, query_history_count,
    record_query_history, search_query_history, set_query_history_enabled,
    step_query_history_newer, step_query_history_older, suggest_query_history,
};
#[cfg(test)]
pub(crate) use launcher::{LauncherVisibilityGuard, clear_file_buffer_for_test};
pub use launcher::{
    current_app_handle, discard_pending_summon, enabled_plugin_hotkeys, hide_launcher, install,
    install_app_handle, launcher_is_visible, pending_summon_is_explicit, safe_startup_hotkey,
    show_launcher, summon_launcher, summon_with_trigger, take_pending_summon_async,
    toggle_buffered_path, toggle_launcher, trigger_for_hotkey_id,
};
#[cfg(test)]
pub(crate) use marks::{ClearMarksGuard, clear_marks_for_test, take_mark_open_log};
pub use marks::{
    MAX_STACKED_MARK_CHIPS, MarkJumpResult, MarkSource, activate_mark, display_mark_label,
    display_mark_target, find_mark_slot, get_mark, infer_mark_candidate, list_marks,
    mark_kind_label, marks_snapshot_items, open_marks_file, remove_mark, save_mark,
    stacked_mark_chips,
};
#[cfg(test)]
pub(crate) use preview::take_quick_look_log;
pub use preview::{
    YankSource, YankedValue, copy_text, load_preview_async, preview_file_page_async,
    quick_look_file, reveal_path, stale_preview, yank_selected_value,
};
pub use runtime::SparkRuntime;
pub use search::{bootstrap_async, is_latest_search_generation, search_async, stale_search};
pub(crate) use summon::cancel_runtime;
#[allow(unused_imports)]
pub use types::{
    ActionFeedback, ActionFuture, BootstrapFuture, BootstrapSnapshot, BrowserSourceCard,
    ControlChoiceSnapshot, FilePreviewSnapshot, HotkeyView, LeapFuture, LeapOutcome,
    PluginHotkeyCard, PreviewDirEntrySnapshot, PreviewFuture, PreviewGrepLineSnapshot,
    PreviewGrepSpanSnapshot, PreviewSnapshot, SearchFuture, SearchSnapshot,
    SecondaryActionSnapshot, SnapshotItem, SnippetCard, SnippetFillField, leap_action, leap_idle,
    leap_preview,
};

#[cfg(test)]
pub(in crate::runtime_bridge) use browse::isolate_test_runtime_dirs;
pub(in crate::runtime_bridge) use catalog::{
    PREFERENCES_FILE, emit_host_config_changed, emit_host_event, spark_config_dir,
};
pub(in crate::runtime_bridge) use mapping::{map_browser_source, map_snippet};
pub use surface::{
    RingTool, active_directory_display, clear_directory_context, context_actions_for_item,
    directory_ring_tools, execute_context_action_async, expand_context_path, set_directory_context,
    view_modes_for_trigger,
};
pub(in crate::runtime_bridge) use triggers::lock_mutex;
pub use triggers::{TriggerPresentation, lookup_trigger_meta};
pub(in crate::runtime_bridge) use types::BoxedFuture;

#[cfg(test)]
pub(crate) use settings_host::ClearAutostartGuard;
pub use settings_host::{
    AutostartToggleError, AutostartView, MessageFuture, QuicklinkCard, UpdateFuture, WebDavDraft,
    WebDavFeedback, WebDavFuture, WebDavView, apply_saved_theme, autostart_plugin,
    check_updates_async, clear_webdav_config, close_settings, current_help_titles,
    current_hotkey_view, current_settings_tab, delete_quicklink, discover_vscode_snippet_sources,
    effective_locale, github_token_saved, import_vscode_snippets, install_update_async,
    list_browser_sources, list_plugin_hotkeys, list_plugins, list_quicklinks, list_snippets,
    load_autostart_view, load_locale_pref, load_theme_pref, load_webdav_config, navigate_settings,
    open_config_path, open_quicklinks_file, open_settings, reload_index_async, save_help_titles,
    save_locale_pref, save_quicklink, save_settings_tab, save_webdav_config, set_autostart_enabled,
    set_return_to_help_index, set_theme_global, settings_sidebar_counts, take_return_to_help_index,
    updater_plugin, updater_snapshot, webdav_pull_async, webdav_push_async, webdav_test_async,
};
#[allow(unused_imports)]
pub(crate) use settings_host::{load_autostart_view_with, set_autostart_enabled_with};

#[cfg(test)]
pub(crate) use notes_host::{
    HermeticClipboardGuard, read_hermetic_clipboard, reset_notes_sync_runtime_for_test,
};
#[allow(unused_imports)]
pub use notes_host::{
    NOTES_AUTOSAVE_DEBOUNCE, NOTES_HOST_PLUGIN_ID, NOTES_WINDOW_LABEL, NOTES_WINDOW_ROUTE,
    NotesOpenTarget, NotesSaveFuture, NotesSaveOutcome, NotesSyncFeedback, NotesSyncFuture,
    NotesSyncSnapshot, active_notes_config_dir, active_notes_store, augment_notes_response,
    close_notes, current_notes_sync_snapshot, execute_launcher_notes_action, format_date_ymd_utc,
    notes_always_on_top, notes_open_options, notify_notes_mutated, open_external_url, open_notes,
    open_notes_with_target, open_settings_sync_tab, save_note_now,
    schedule_debounced_note_save_async, set_notes_always_on_top, stage_notes_open_target,
    sync_notes_now_async, take_notes_open_target, today_date_ymd,
};

#[cfg(test)]
mod tests_grep_preview;
#[cfg(test)]
mod tests_hotpath;
#[cfg(test)]
mod tests_part1;
#[cfg(test)]
mod tests_part2;
#[cfg(test)]
mod tests_part3;
#[cfg(test)]
mod tests_part4;
#[cfg(test)]
mod tests_part5;
#[cfg(test)]
mod tests_support;
