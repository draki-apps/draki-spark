//! Shared native Quick Notes store operating on `<config_dir>/notes/*.md`.
//!
//! Notes remain plain UTF-8 Markdown files on disk so users can edit or back them up
//! in any external Markdown editor, while pins and soft-delete tombstones live in
//! `<config_dir>/notes/.notes-meta.json` for conflict-safe WebDAV synchronization.

mod io;
mod markdown;
mod model;
mod search;
mod sha256;
mod store;
mod store_ops;
mod validate;

#[cfg(test)]
mod tests;

pub use io::{
    atomic_write_note_bytes, format_utc_compact_timestamp, read_regular_utf8, unix_now_ms,
};
pub use markdown::{
    compute_stats, extract_tags, extract_title_and_preview, toggle_checkbox_at_line,
};
pub(crate) use model::NoteRevisionMeta;
pub use model::{
    NOTES_DIR_NAME, NOTES_META_FILE, NOTES_META_SCHEMA_VERSION, NoteDocument, NotePinMeta,
    NoteStats, NoteSummary, NoteTombstone, NotesMeta, SCRATCHPAD_NOTE_ID, TOMBSTONE_RETENTION_MS,
};
pub use search::filter_note_summaries;
pub use sha256::sha256_hex;
pub use store::NotesStore;
pub use validate::{
    format_conflict_filename, is_conflict_note_filename, is_daily_note_filename,
    is_windows_reserved_stem, slugify_note_stem, validate_daily_date_ymd, validate_note_filename,
};
