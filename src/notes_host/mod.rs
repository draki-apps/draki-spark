//! Host bridge for the floating `/notes` window, 300ms debounced auto-save,
//! 15s debounced WebDAV auto-sync, and launcher `note` command integration.

mod launcher;
mod save;
mod sync;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_save;

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use draki_runtime::{WindowCommand, WindowOpenOptions};
use spark_core::notes::NotesStore;

pub use launcher::{NOTES_HOST_PLUGIN_ID, augment_notes_response, execute_launcher_notes_action};
pub use save::{
    NOTES_AUTOSAVE_DEBOUNCE, NotesSaveFuture, NotesSaveOutcome, save_note_now,
    schedule_debounced_note_save_async,
};
#[cfg(test)]
pub(crate) use sync::reset_notes_sync_runtime_for_test;
pub use sync::{
    NotesSyncFeedback, NotesSyncFuture, NotesSyncSnapshot, current_notes_sync_snapshot,
    notify_notes_mutated, sync_notes_now_async,
};

pub const NOTES_WINDOW_LABEL: &str = "notes";
pub const NOTES_WINDOW_ROUTE: &str = "/notes";

/// Requested target when summoning the floating `/notes` window from the launcher or tray.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NotesOpenTarget {
    #[default]
    Default,
    NoteId(String),
    NewNote,
    DailyToday,
}

#[derive(Debug)]
struct NotesWindowNav {
    pending_target: NotesOpenTarget,
    always_on_top: bool,
}

impl Default for NotesWindowNav {
    fn default() -> Self {
        Self {
            pending_target: NotesOpenTarget::Default,
            always_on_top: true,
        }
    }
}

fn notes_nav_state() -> &'static Mutex<NotesWindowNav> {
    static STATE: OnceLock<Mutex<NotesWindowNav>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(NotesWindowNav::default()))
}

/// Window configuration for the borderless GPUI glass floating `/notes` window.
pub fn notes_open_options() -> WindowOpenOptions {
    let always_on_top = notes_always_on_top();
    WindowOpenOptions::new(NOTES_WINDOW_LABEL)
        .route(NOTES_WINDOW_ROUTE)
        .title("Spark Notes")
        .size(820.0, 560.0)
        .min_size(520.0, 360.0)
        .decorations(false)
        .transparent_titlebar(true)
        .blurred_background(true)
        .resizable(true)
        .always_on_top(always_on_top)
        .focus_if_exists(true)
}

pub fn notes_always_on_top() -> bool {
    super::lock_mutex(notes_nav_state()).always_on_top
}

pub fn set_notes_always_on_top(always_on_top: bool) -> bool {
    super::lock_mutex(notes_nav_state()).always_on_top = always_on_top;
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.window(WindowCommand::for_window(
            NOTES_WINDOW_LABEL,
            WindowCommand::SetAlwaysOnTop(always_on_top),
        ));
    }
    always_on_top
}

pub fn stage_notes_open_target(target: NotesOpenTarget) {
    super::lock_mutex(notes_nav_state()).pending_target = target;
}

pub fn take_notes_open_target() -> NotesOpenTarget {
    std::mem::take(&mut super::lock_mutex(notes_nav_state()).pending_target)
}

pub fn open_notes() {
    open_notes_with_target(NotesOpenTarget::Default);
}

pub fn open_notes_with_target(target: NotesOpenTarget) {
    open_notes_for(
        target,
        crate::session_mode::SessionPolicy::from_env().keep_launcher_open_with_settings,
    );
}

pub(crate) fn open_notes_for(target: NotesOpenTarget, keep_launcher_open: bool) {
    stage_notes_open_target(target);
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.open_window(notes_open_options());
        let _ = handle.emit_plugin_event("spark-notes", "summoned", "");
    }
    if !keep_launcher_open {
        super::hide_launcher();
    }
}

pub fn close_notes() {
    close_notes_for(
        crate::session_mode::SessionPolicy::from_env().keep_launcher_open_with_settings,
    );
}

pub(crate) fn close_notes_for(keep_launcher_open: bool) {
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.close_window(NOTES_WINDOW_LABEL);
    }
    if keep_launcher_open {
        super::show_launcher();
    }
}

pub fn open_settings_sync_tab() {
    super::save_settings_tab("sync");
    if let Some(handle) = super::current_app_handle() {
        let _ = handle.open_window(super::settings_host::settings_open_options());
    }
}

pub fn open_external_url(url: &str) {
    let _ = super::install().open_url(url);
}

pub fn active_notes_config_dir() -> PathBuf {
    #[cfg(test)]
    super::isolate_test_runtime_dirs();
    super::spark_config_dir()
}

pub fn active_notes_store() -> NotesStore {
    NotesStore::new(active_notes_config_dir())
}

/// Formats `unix_ms` into `YYYY-MM-DD` for Daily Notes (`<notes_dir>/YYYY-MM-DD.md`).
pub fn format_date_ymd_utc(unix_ms: i64) -> String {
    let secs = unix_ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year_base = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year_base + 1 } else { year_base };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn today_date_ymd() -> String {
    format_date_ymd_utc(spark_core::notes::unix_now_ms())
}

#[cfg(test)]
pub(crate) struct HermeticClipboardGuard {
    previous: Option<super::types::OsClipboard>,
}

#[cfg(test)]
impl HermeticClipboardGuard {
    pub(crate) fn install() -> Self {
        let runtime = super::install();
        let previous = super::lock_mutex(&runtime.clipboard_io).take();
        super::lock_mutex(&runtime.test_clipboard).clear();
        Self { previous }
    }
}

#[cfg(test)]
impl Drop for HermeticClipboardGuard {
    fn drop(&mut self) {
        let runtime = super::install();
        super::lock_mutex(&runtime.test_clipboard).clear();
        *super::lock_mutex(&runtime.clipboard_io) = self.previous.take();
    }
}

#[cfg(test)]
pub(crate) fn read_hermetic_clipboard() -> String {
    let runtime = super::install();
    super::lock_mutex(&runtime.test_clipboard).clone()
}
