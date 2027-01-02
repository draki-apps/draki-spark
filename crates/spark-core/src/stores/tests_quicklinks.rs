use super::io::corrupt_backup_path;
use super::*;

#[test]
fn seeds_three_defaults_backs_up_corrupt_json_and_recovers_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("config");
    let store = QuicklinkStore::new(&nested);
    assert!(!store.file_path().exists());
    let entries = store.list();
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.id.as_str())
            .collect::<Vec<_>>(),
        ["crates-io", "npm", "mdn-docs"]
    );
    assert_eq!(entries[0].keyword, "crate");
    assert_eq!(
        entries[0].url_template,
        "https://crates.io/search?q={query}"
    );
    assert_eq!(entries[1].name, "npm");
    assert_eq!(
        entries[1].url_template,
        "https://www.npmjs.com/search?q={query}"
    );
    assert_eq!(entries[2].keyword, "mdn");
    assert_eq!(
        entries[2].url_template,
        "https://developer.mozilla.org/en-US/search?q={query}"
    );
    let seeded = std::fs::read(store.file_path()).unwrap();
    assert!(seeded.windows(12).any(|window| window == b"\"quicklinks\""));
    assert_eq!(store.list(), entries);
    assert_eq!(std::fs::read(store.file_path()).unwrap(), seeded);

    let custom =
        br#"[{"id":"hi","name":"Hello","keyword":"hi","url_template":"https://example.com/{query}"}]"#;
    std::fs::write(store.file_path(), custom).unwrap();
    assert_eq!(store.list().len(), 1);
    assert_eq!(store.list()[0].id, "hi");
    assert_eq!(std::fs::read(store.file_path()).unwrap(), custom);

    // Corrupt JSON is preserved in quicklinks.json.corrupt and falls back to defaults.
    std::fs::write(store.file_path(), b"{broken-quicklinks").unwrap();
    let recovered = store.list();
    assert_eq!(recovered.len(), 3);
    assert_eq!(
        std::fs::read(corrupt_backup_path(&store.file_path())).unwrap(),
        b"{broken-quicklinks"
    );
}

#[test]
fn crud_rejects_dangerous_schemes_roundtrips_and_recovers_from_corrupt_or_poisoned_state() {
    let dir = tempfile::tempdir().unwrap();
    let store = QuicklinkStore::new(dir.path());
    let path = store.file_path();

    let err = store
        .upsert(None, "  ".into(), "x".into(), "https://example.com".into())
        .unwrap_err();
    assert!(err.to_string().contains("name"));
    let err = store
        .upsert(None, "Hello".into(), "x".into(), " \n ".into())
        .unwrap_err();
    assert!(err.to_string().contains("url"));
    let err = store
        .upsert(
            None,
            "Hello".into(),
            "my link".into(),
            "https://example.com".into(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("whitespace"));
    for scheme in [
        "javascript:alert(1)",
        "  JaVaScRiPt:alert(1)",
        "data:text/html,hi",
        "file:///etc/passwd",
        "vbscript:msgbox(1)",
    ] {
        let err = store
            .upsert(None, "Bad".into(), "bad".into(), scheme.into())
            .unwrap_err();
        assert!(err.to_string().contains("not allowed"), "{scheme} => {err}");
    }
    let err = store
        .upsert(None, "Bad".into(), "bad".into(), "//evil.com".into())
        .unwrap_err();
    assert!(err.to_string().contains("local path"));
    let err = store
        .upsert(None, "Bad".into(), "bad".into(), "example.com".into())
        .unwrap_err();
    assert!(err.to_string().contains("local path"));
    assert!(!path.exists());

    let created = store
        .upsert(
            None,
            " Hello World ".into(),
            " Docs ".into(),
            " https://example.com/search?q={query} ".into(),
        )
        .unwrap();
    assert_eq!(created.len(), 4);
    let hello = created
        .iter()
        .find(|entry| entry.name == "Hello World")
        .unwrap();
    assert_eq!(hello.id, "hello-world");
    assert_eq!(hello.keyword, "docs");
    assert_eq!(hello.url_template, "https://example.com/search?q={query}");
    for entry in std::fs::read_dir(dir.path()).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".tmp"), "unexpected temp file {name}");
    }

    let again = store
        .upsert(
            None,
            "Hello World".into(),
            "docs2".into(),
            "https://example.com/again".into(),
        )
        .unwrap();
    let second = again
        .iter()
        .find(|entry| entry.url_template == "https://example.com/again")
        .unwrap();
    assert_eq!(second.id, "hello-world-2");

    let err = store
        .upsert(
            None,
            "Dup".into(),
            " Crate ".into(),
            "https://example.com/dup".into(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("already used"));
    let err = store
        .upsert(
            None,
            "Spaced".into(),
            "spaced".into(),
            "https://example.com/a b".into(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("whitespace"));

    let updated = store
        .upsert(
            Some("hello-world".into()),
            "Hello".into(),
            "docs".into(),
            "vscode://file/{raw_query}".into(),
        )
        .unwrap();
    let hello = updated
        .iter()
        .find(|entry| entry.id == "hello-world")
        .unwrap();
    assert_eq!(hello.name, "Hello");
    assert_eq!(hello.keyword, "docs");
    assert_eq!(hello.url_template, "vscode://file/{raw_query}");

    let inserted = store
        .upsert(
            Some("custom_id".into()),
            "Custom".into(),
            "obs".into(),
            "obsidian://open?vault=notes".into(),
        )
        .unwrap();
    assert!(inserted.iter().any(|entry| {
        entry.id == "custom_id" && entry.url_template == "obsidian://open?vault=notes"
    }));
    store
        .upsert(
            None,
            "Notes".into(),
            "note".into(),
            "~/notes/{raw_query}.md".into(),
        )
        .unwrap();
    store
        .upsert(None, "Tmp".into(), "tmp".into(), "/tmp/{query}".into())
        .unwrap();
    store
        .upsert(
            None,
            "Http".into(),
            "http".into(),
            "http://127.0.0.1:8080/{query}".into(),
        )
        .unwrap();

    let err = store
        .upsert(
            Some("../nope".into()),
            "Bad".into(),
            "nope".into(),
            "https://example.com".into(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("invalid"));

    let symbol = store
        .upsert(None, "链接".into(), String::new(), "/tmp/notes".into())
        .unwrap();
    assert!(symbol.iter().any(|entry| entry.id == "quicklink"));

    let before = std::fs::read(&path).unwrap();
    let err = store
        .upsert(
            None,
            "Js".into(),
            "js".into(),
            "javascript:alert(document.domain)".into(),
        )
        .unwrap_err();
    assert!(err.to_string().contains("javascript"));
    assert_eq!(std::fs::read(&path).unwrap(), before);

    let deleted = store.delete("hello-world").unwrap();
    assert!(deleted.iter().all(|entry| entry.id != "hello-world"));
    let bytes = std::fs::read(&path).unwrap();
    assert!(store.delete("missing").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    // Mutation on a corrupt quicklinks.json backs up to .corrupt and recovers defaults + new entry.
    std::fs::write(&path, b"{corrupt-before-upsert").unwrap();
    let healed = store
        .upsert(
            None,
            "Keep".into(),
            "keep".into(),
            "https://example.com".into(),
        )
        .unwrap();
    assert_eq!(healed.len(), 4);
    assert_eq!(
        std::fs::read(corrupt_backup_path(&path)).unwrap(),
        b"{corrupt-before-upsert"
    );

    // Poisoned store mutex recovers without panicking.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = store.io.lock().unwrap();
        panic!("simulate poisoned quicklink mutex");
    }));
    assert_eq!(store.list().len(), 4);
}
