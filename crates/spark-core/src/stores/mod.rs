//! Settings persistence shared by the host: snippets, quicklinks, SQLite frecency, and editor imports.

mod cache;
mod clock;
pub(crate) mod io;
mod marks;
mod placeholders;
mod quicklinks;
mod snippets;
pub mod sqlite;
mod sqlite_conn;
mod vscode_import;
mod vscode_parse;
mod vscode_walk;

#[cfg(test)]
mod tests_marks;
#[cfg(test)]
mod tests_quicklinks;
#[cfg(test)]
mod tests_snippets;
#[cfg(test)]
mod tests_sqlite;
#[cfg(test)]
mod tests_vscode;

pub use marks::{MarkEntry, MarkKind, MarkStore};
pub use placeholders::{
    SnippetPlaceholder, has_snippet_placeholders, parse_snippet_placeholders,
    render_snippet_with_values,
};
pub use quicklinks::{QuicklinkEntry, QuicklinkStore};
pub use snippets::{SnippetEntry, SnippetStore};
pub use sqlite::{
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS, SqliteFrecencyRecord, SqliteFrecencyStore, open_wal_sqlite,
    validate_sqlite_db_path,
};
pub use vscode_import::{SnippetImportReport, SnippetImportSource, import_vscode_snippets};
pub use vscode_parse::parse_vscode_snippets_jsonc;
pub use vscode_walk::discover_vscode_snippet_sources;
