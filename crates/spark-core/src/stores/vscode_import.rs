//! Merge VS Code-compatible snippet files into `snippets.json`.

use std::path::Path;

use super::snippets::{load_for_mutation, write_entries};
use super::vscode_walk::scan_vscode_source;

/// An editor snippet directory that exists and contains snippet files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetImportSource {
    pub id: String,
    pub label: String,
    pub path: std::path::PathBuf,
    pub file_count: usize,
}

/// Counts from one VS Code / Neovim snippet import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetImportReport {
    pub imported: usize,
    pub updated: usize,
    pub skipped: usize,
    /// Snippets stored in `snippets.json` after the import.
    pub total_snippets: usize,
}

pub(super) fn import_vscode_into(
    store: &Path,
    source: &Path,
) -> anyhow::Result<SnippetImportReport> {
    let scanned = scan_vscode_source(source)?;
    if scanned.entries.is_empty() {
        return Ok(SnippetImportReport {
            imported: 0,
            updated: 0,
            skipped: scanned.skipped,
            total_snippets: stored_snippet_count(store)?,
        });
    }
    let mut snippets = load_for_mutation(store)?;
    let mut imported = 0usize;
    let mut updated = 0usize;
    for entry in scanned.entries {
        if let Some(existing) = snippets.iter_mut().find(|snippet| snippet.id == entry.id) {
            existing.name = entry.name;
            existing.keywords = entry.keywords;
            existing.body = entry.body;
            updated += 1;
        } else {
            snippets.push(entry);
            imported += 1;
        }
    }
    write_entries(store, &snippets)?;
    Ok(SnippetImportReport {
        imported,
        updated,
        skipped: scanned.skipped,
        total_snippets: snippets.len(),
    })
}

fn stored_snippet_count(path: &Path) -> anyhow::Result<usize> {
    if !path.exists() {
        return Ok(0);
    }
    Ok(load_for_mutation(path)?.len())
}

/// Import a snippet file or directory into an existing `snippets.json` path.
pub fn import_vscode_snippets(
    store_file: &Path,
    source: &Path,
) -> anyhow::Result<SnippetImportReport> {
    import_vscode_into(store_file, source)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stores::snippets::SnippetStore;
    use crate::stores::vscode_parse::{
        parse_vscode_snippets_detailed, parse_vscode_snippets_jsonc,
    };

    #[test]
    fn parses_jsonc_without_corrupting_strings() {
        let text = r##"{
          // header comment
          "$schema": "https://example.com/schema",
          "Url": {
            "prefix": "url",
            "body": "https://example.com/a//b a/*b*/c ${1:val}",
            "description": "a/*b*/c",
          },
          /* block
             "body": "NOPE",
          */
          "Keep": {
            "prefix": ["log", " log ", "clg", ""],
            "body": ["console.log(${1:val});", "$0", "#endif // !${1}"],
            "description": ["Log value", "extra"],
            "scope": "typescript, javascript",
          },
          "StringBody": { "prefix": "echo", "body": "echo ${1:val}\n$0" },
          "Empty": { "prefix": "nope", "body": ["", "   "] },
          "": { "prefix": "blank", "body": "from description", "description": ["Title line", "more"] },
          "Print log": { "prefix": "log", "body": "A" },
          "print_log": { "prefix": "other", "body": "B" }
        }"##;
        let snippets = parse_vscode_snippets_jsonc(text, "global").unwrap();
        let url = snippets
            .iter()
            .find(|snippet| snippet.name == "Url")
            .unwrap();
        assert_eq!(url.body, "https://example.com/a//b a/*b*/c ${1:val}");
        assert!(!url.body.contains("NOPE"));
        assert_eq!(url.id, "vscode:global:url");
        assert_eq!(url.keywords, vec!["url".to_owned()]);
        let keep = snippets
            .iter()
            .find(|snippet| snippet.name == "Keep")
            .unwrap();
        assert_eq!(keep.body, "console.log(${1:val});\n$0\n#endif // !${1}");
        assert_eq!(
            keep.keywords,
            vec![
                "log".to_owned(),
                "clg".to_owned(),
                "typescript".to_owned(),
                "javascript".to_owned()
            ]
        );
        let string_body = snippets
            .iter()
            .find(|snippet| snippet.name == "StringBody")
            .unwrap();
        assert_eq!(string_body.body, "echo ${1:val}\n$0");
        assert!(snippets.iter().all(|snippet| snippet.name != "Empty"));
        let blank = snippets
            .iter()
            .find(|snippet| snippet.body == "from description")
            .unwrap();
        assert_eq!(blank.name, "Title line");
        assert_eq!(
            snippets
                .iter()
                .find(|snippet| snippet.body == "A")
                .unwrap()
                .id,
            "vscode:global:print-log"
        );
        assert_eq!(
            snippets
                .iter()
                .find(|snippet| snippet.body == "B")
                .unwrap()
                .id,
            "vscode:global:print-log-2"
        );
        assert_eq!(parse_vscode_snippets_detailed(text, "global").unwrap().1, 1);
    }

    #[test]
    fn backs_up_corrupt_snippets_file_and_recovers_on_import() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("rust.json");
        std::fs::write(
            source.as_path(),
            r#"{"Fn":{"prefix":"fn","body":"fn ${1:name}() {$0}"}}"#,
        )
        .unwrap();
        let store = dir.path().join("snippets.json");
        std::fs::write(&store, b"{").unwrap();
        let report = import_vscode_into(&store, &source).expect("recover corrupt store");
        assert_eq!(report.imported, 1);
        assert_eq!(report.total_snippets, 7);
        assert_eq!(
            std::fs::read(dir.path().join("snippets.json.corrupt")).unwrap(),
            b"{"
        );
        let recovered = SnippetStore::new(dir.path()).list();
        assert!(recovered.iter().any(|s| s.id == "vscode:rust:fn"));
        assert!(recovered.iter().any(|s| s.id == "date"));
    }

    #[test]
    fn imports_vscode_snippets_from_a_temp_fixture() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("snippets");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("rust.json"),
            r##"{
              "attribute-macro": {"prefix":"macro_attribute","body":["#[${1:attribute_name}]","$0"]},
              "derive": {"prefix":"derive","body":"#[derive(${1:Debug})]\n$0"},
              "test": {"prefix":"t","body":"#[test]\nfn ${1:name}() {\n    $0\n}"},
              "mod": {"prefix":"mod","body":"mod ${1:name} {\n    $0\n}"}
            }"##,
        ).unwrap();
        std::fs::write(
            source.join("c.json"),
            r##"{
              "ifndef-cpp": {"prefix":"guard","body":"#ifndef ${1:HEADER_H}\n#define $1\n$0\n#endif // !${1}"},
              "include": {"prefix":"inc","body":"#include \"${1:stdio.h}\"\n$0"},
              "printf": {"prefix":"pr","body":"printf(\"${1:%s}\\n\", $0);"},
              "main": {"prefix":"main","body":"int main(void) {\n    $0\n    return 0;\n}"}
            }"##,
        ).unwrap();
        std::fs::write(
            source.join("asciidoc.json"),
            r#"{
              "comment": {"prefix":"c","body":"// $0"},
              "comment-block": {"prefix":"cb","body":["////","$1","////","$0"]}
            }"#,
        )
        .unwrap();
        std::fs::write(
            source.join("restructuredtext.json"),
            r#"{"code":{"prefix":"code","body":".. code-block:: ${1:python}\n\n   $0","scope":"source.rst"}}"#,
        ).unwrap();
        let store_file = dir.path().join("snippets.json");
        let report = import_vscode_into(&store_file, &source).unwrap();
        assert!(report.imported >= 8, "imported {}", report.imported);
        let store = SnippetStore::new(dir.path());
        let entries = store.list();
        let rust = entries
            .iter()
            .find(|snippet| snippet.id == "vscode:rust:attribute-macro")
            .unwrap();
        assert!(rust.body.contains("${1:attribute_name}"));
        assert!(rust.body.contains("$0"));
        assert!(
            rust.keywords
                .iter()
                .any(|keyword| keyword == "macro_attribute")
        );
        assert!(rust.keywords.iter().any(|keyword| keyword == "rust"));
        let guard = entries
            .iter()
            .find(|snippet| snippet.id == "vscode:c:ifndef-cpp")
            .unwrap();
        assert!(guard.body.contains("#endif // !${1}"));
        let comment = entries
            .iter()
            .find(|snippet| snippet.id == "vscode:asciidoc:comment")
            .unwrap();
        assert_eq!(comment.body, "// $0");
        let block = entries
            .iter()
            .find(|snippet| snippet.id == "vscode:asciidoc:comment-block")
            .unwrap();
        assert_eq!(block.body, "////\n$1\n////\n$0");
        let code = entries
            .iter()
            .find(|snippet| snippet.id == "vscode:restructuredtext:code")
            .unwrap();
        assert!(code.body.contains("${1:python}"));
        assert!(code.keywords.iter().any(|keyword| keyword == "source.rst"));
        let again = import_vscode_into(&store_file, &source).unwrap();
        assert_eq!(again.imported, 0);
        assert_eq!(again.updated, report.imported);
    }
}
