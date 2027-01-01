use super::*;

#[test]
fn directory_import_skips_package_json_and_reimport_updates() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("incoming");
    let nested = source.join("nested").join("deep").join("level3");
    std::fs::create_dir_all(nested.join("level4")).unwrap();
    std::fs::write(source.join("package.json"), r#"{"name":"pack"}"#).unwrap();
    std::fs::write(source.join("nested").join("package.json"), "{}").unwrap();
    std::fs::write(source.join("bad.json"), "{ this is not json").unwrap();
    std::fs::write(
        source.join(".hidden.json"),
        r#"{"Hidden":{"prefix":"h","body":"no"}}"#,
    )
    .unwrap();
    std::fs::write(
        source.join("global.code-snippets"),
        r#"{
          // comment
          "Print log": {
            "prefix": ["log", "clg"],
            "body": ["console.log(${1:val});", "$0"],
            "description": "Log value",
            "scope": "typescript, javascript",
          },
        }"#,
    )
    .unwrap();
    std::fs::write(
        source.join("nested").join("typescript.json"),
        r#"{"Comp":{"prefix":"comp","body":["const ${1:name} = ${2:value};","$0"]},"Nope":{"prefix":"nope","body":["", " "]}}"#,
    )
    .unwrap();
    std::fs::write(
        source.join("nested").join("deep").join("more.json"),
        r#"{"Deep":{"prefix":"deep","body":"deep ${1:val}"}}"#,
    )
    .unwrap();
    std::fs::write(
        nested.join("still.json"),
        r#"{"Still":{"prefix":"still","body":"still $0"}}"#,
    )
    .unwrap();
    std::fs::write(
        nested.join("level4").join("too-deep.json"),
        r#"{"TooDeep":{"prefix":"too","body":"nope"}}"#,
    )
    .unwrap();

    let store = SnippetStore::new(dir.path());
    let report = store.import_vscode(&source).unwrap();
    assert_eq!(report.imported, 4);
    assert_eq!(report.updated, 0);
    assert_eq!(report.skipped, 4);
    assert_eq!(report.total_snippets, 10);
    let entries = store.list();
    assert!(entries.iter().any(|snippet| snippet.id == "date"));
    let log = entries
        .iter()
        .find(|snippet| snippet.id == "vscode:global:print-log")
        .unwrap();
    assert_eq!(log.name, "Print log");
    assert_eq!(log.body, "console.log(${1:val});\n$0");
    assert_eq!(
        log.keywords,
        vec![
            "log".to_owned(),
            "clg".to_owned(),
            "typescript".to_owned(),
            "javascript".to_owned()
        ]
    );
    assert!(
        entries
            .iter()
            .any(|snippet| snippet.id == "vscode:typescript:comp")
    );
    assert!(
        entries
            .iter()
            .any(|snippet| snippet.id == "vscode:more:deep")
    );
    assert!(
        entries
            .iter()
            .any(|snippet| snippet.id == "vscode:still:still")
    );
    assert!(entries.iter().all(|snippet| snippet.name != "TooDeep"));
    assert!(entries.iter().all(|snippet| snippet.name != "Hidden"));

    std::fs::write(
        source.join("global.code-snippets"),
        r#"{"Print log":{"prefix":["log","clg"],"body":"UPDATED ${1:val}\n$0","scope":"typescript, javascript"}}"#,
    )
    .unwrap();
    store
        .upsert(
            None,
            "Hand Written".into(),
            vec!["hand".into()],
            "keep me".into(),
        )
        .unwrap();
    let again = store.import_vscode(&source).unwrap();
    assert_eq!(again.imported, 0);
    assert_eq!(again.updated, 4);
    assert_eq!(again.total_snippets, 11);
    let entries = store.list();
    assert_eq!(
        entries
            .iter()
            .filter(|snippet| snippet.id.starts_with("vscode:"))
            .count(),
        4
    );
    assert_eq!(
        entries
            .iter()
            .find(|snippet| snippet.id == "vscode:global:print-log")
            .unwrap()
            .body,
        "UPDATED ${1:val}\n$0"
    );
    assert!(
        entries
            .iter()
            .any(|snippet| snippet.name == "Hand Written" && snippet.body == "keep me")
    );
    assert!(entries.iter().any(|snippet| snippet.id == "date"));
}
