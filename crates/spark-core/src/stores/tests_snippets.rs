use super::io::corrupt_backup_path;
use super::*;

#[test]
fn seeds_six_defaults_backs_up_corrupt_json_and_recovers_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let store = SnippetStore::new(dir.path());
    let path = store.file_path();
    assert!(!path.exists());
    let snippets = store.list();
    assert_eq!(snippets.len(), 6);
    let ids: Vec<_> = snippets.iter().map(|snippet| snippet.id.as_str()).collect();
    assert_eq!(ids, ["date", "now", "uuid", "shrug", "lgtm", "codeblock"]);
    assert_eq!(snippets[3].body, "¯\\_(ツ)_/¯");
    let seeded = std::fs::read(&path).unwrap();
    assert_eq!(store.list(), snippets);
    assert_eq!(std::fs::read(&path).unwrap(), seeded);

    let bytes = br#"{"snippets":[{"id":"hi","name":"Hello","keywords":["hi"],"body":"hello"}]}"#;
    std::fs::write(&path, bytes).unwrap();
    let loaded = store.list();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "hi");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    std::fs::write(&path, b"{corrupt-snippets").unwrap();
    let recovered = store.list();
    assert_eq!(recovered.len(), 6);
    assert_eq!(
        std::fs::read(corrupt_backup_path(&path)).unwrap(),
        b"{corrupt-snippets"
    );
}

#[test]
fn crud_validates_creates_unique_ids_updates_deletes_and_recovers_poisoned_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = SnippetStore::new(dir.path());
    let path = store.file_path();
    let err = store
        .upsert(None, "  ".into(), vec![], "body".into())
        .unwrap_err();
    assert!(err.to_string().contains("name"));
    let err = store
        .upsert(None, "Hello".into(), vec![], " \n ".into())
        .unwrap_err();
    assert!(err.to_string().contains("body"));
    assert!(!path.exists());

    let created = store
        .upsert(
            None,
            "Hello World".into(),
            vec![" hi ".into(), "HI".into(), " ".into(), "wave".into()],
            " hello ".into(),
        )
        .unwrap();
    assert_eq!(created.len(), 7);
    let hello = created
        .iter()
        .find(|snippet| snippet.name == "Hello World")
        .unwrap();
    assert_eq!(hello.id, "hello-world");
    assert_eq!(hello.body, "hello");
    assert_eq!(hello.keywords, vec!["hi".to_owned(), "wave".to_owned()]);
    for entry in std::fs::read_dir(dir.path()).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".tmp"), "unexpected temp file {name}");
    }

    let again = store
        .upsert(None, "Hello World".into(), vec![], "again".into())
        .unwrap();
    let second = again
        .iter()
        .find(|snippet| snippet.body == "again")
        .unwrap();
    assert_eq!(second.id, "hello-world-2");

    let updated = store
        .upsert(
            Some("hello-world".into()),
            "Hello".into(),
            vec!["yo".into()],
            "updated".into(),
        )
        .unwrap();
    let hello = updated
        .iter()
        .find(|snippet| snippet.id == "hello-world")
        .unwrap();
    assert_eq!(hello.name, "Hello");
    assert_eq!(hello.body, "updated");
    assert_eq!(hello.keywords, vec!["yo".to_owned()]);

    let inserted = store
        .upsert(
            Some("custom_id".into()),
            "Custom".into(),
            vec![],
            "custom body".into(),
        )
        .unwrap();
    assert!(inserted.iter().any(|snippet| snippet.id == "custom_id"));
    let err = store
        .upsert(Some("../nope".into()), "Bad".into(), vec![], "x".into())
        .unwrap_err();
    assert!(err.to_string().contains("invalid"));

    let symbol = store
        .upsert(None, "日期".into(), vec![], "body".into())
        .unwrap();
    assert!(symbol.iter().any(|snippet| snippet.id == "snippet"));

    let deleted = store.delete("hello-world").unwrap();
    assert!(deleted.iter().all(|snippet| snippet.id != "hello-world"));
    let bytes = std::fs::read(&path).unwrap();
    assert!(store.delete("missing").is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);

    // Corrupt file on upsert is backed up to snippets.json.corrupt and recovered cleanly.
    std::fs::write(&path, b"{truncated").unwrap();
    let healed = store
        .upsert(None, "Keep".into(), vec!["keep".into()], "safe".into())
        .unwrap();
    assert_eq!(healed.len(), 7);
    assert_eq!(
        std::fs::read(corrupt_backup_path(&path)).unwrap(),
        b"{truncated"
    );
    assert_eq!(store.get("keep").unwrap().body, "safe");

    // Poisoned store mutex recovers cleanly without panicking.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = store.io.lock().unwrap();
        panic!("simulate poisoned snippet mutex");
    }));
    assert_eq!(store.list().len(), 7);
    assert!(path.ends_with("snippets.json"));
}
