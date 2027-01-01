//! Settings persistence shared by the host: snippets, quicklinks, and editor imports.

mod clock;
mod io;
mod marks;
mod placeholders;
mod quicklinks;
mod snippets;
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
mod tests_vscode;

pub use marks::{MarkEntry, MarkKind, MarkStore};
pub use placeholders::{
    SnippetPlaceholder, has_snippet_placeholders, parse_snippet_placeholders,
    render_snippet_with_values,
};
pub use quicklinks::{QuicklinkEntry, QuicklinkStore};
pub use snippets::{SnippetEntry, SnippetStore};
pub use vscode_import::{SnippetImportReport, SnippetImportSource, import_vscode_snippets};
pub use vscode_parse::parse_vscode_snippets_jsonc;
pub use vscode_walk::discover_vscode_snippet_sources;
