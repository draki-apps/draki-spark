use super::io::{StoreFileRead, corrupt_backup_path, read_bounded_bytes, read_store_file};
use super::*;

fn sample_mark(slot: char, label: &str, kind: MarkKind, target: &str) -> MarkEntry {
    MarkEntry {
        slot,
        label: label.to_owned(),
        kind,
        target: target.to_owned(),
        icon_key: String::new(),
        pinned_at_ms: 1_700_000_000_000,
    }
}

#[test]
fn load_save_roundtrip_and_deterministic_slot_ordering() {
    let dir = tempfile::tempdir().unwrap();
    let config_dir = dir.path().join("nested-config");

    let empty = MarkStore::load(&config_dir);
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(!MarkStore::file_path(&config_dir).exists());

    let mut store = MarkStore::new();
    store
        .set(MarkEntry {
            slot: 'Z',
            label: "  Docs  ".to_owned(),
            kind: MarkKind::Url,
            target: "  https://docs.example.com  ".to_owned(),
            icon_key: " globe ".to_owned(),
            pinned_at_ms: 200,
        })
        .unwrap();
    store
        .set(sample_mark(
            'a',
            "Workspace",
            MarkKind::Dir,
            "/workspace/app",
        ))
        .unwrap();
    store
        .set(sample_mark(
            'M',
            "Notes",
            MarkKind::File,
            "/workspace/notes.md",
        ))
        .unwrap();
    store
        .set(sample_mark(
            'c',
            "Terminal",
            MarkKind::App,
            "/Applications/Terminal.app",
        ))
        .unwrap();

    store.save(&config_dir).unwrap();
    let path = MarkStore::file_path(&config_dir);
    assert!(path.exists());
    for entry in std::fs::read_dir(&config_dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(!name.ends_with(".tmp"), "unexpected temp file {name}");
    }

    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).expect("valid marks.json");
    assert_eq!(raw["version"], 1);
    let disk_marks = raw["marks"].as_array().unwrap();
    let disk_slots: Vec<&str> = disk_marks
        .iter()
        .map(|entry| entry["slot"].as_str().unwrap())
        .collect();
    assert_eq!(disk_slots, vec!["a", "c", "m", "z"]);
    assert_eq!(disk_marks[0]["label"], "Workspace");
    assert_eq!(disk_marks[0]["kind"], "dir");
    assert_eq!(disk_marks[0]["target"], "/workspace/app");
    assert_eq!(disk_marks[3]["label"], "Docs");
    assert_eq!(disk_marks[3]["kind"], "url");
    assert_eq!(disk_marks[3]["target"], "https://docs.example.com");
    assert_eq!(disk_marks[3]["icon_key"], "globe");
    assert_eq!(disk_marks[3]["pinned_at_ms"], 200);

    let loaded = MarkStore::load(&config_dir);
    assert_eq!(loaded, store);
    let slots: Vec<char> = loaded.list().into_iter().map(|m| m.slot).collect();
    assert_eq!(slots, vec!['a', 'c', 'm', 'z']);

    let z = loaded.get('Z').unwrap();
    assert_eq!(z.slot, 'z');
    assert_eq!(z.label, "Docs");
    assert_eq!(z.target, "https://docs.example.com");
    assert_eq!(z.icon_key, "globe");
    assert_eq!(z.kind, MarkKind::Url);

    store.remove('c');
    store
        .set(sample_mark(
            'm',
            "Updated Notes",
            MarkKind::File,
            "/workspace/notes-v2.md",
        ))
        .unwrap();
    store.save(&config_dir).unwrap();
    let reloaded = MarkStore::load(&config_dir);
    assert_eq!(reloaded, store);
    let reloaded_slots: Vec<char> = reloaded.list().into_iter().map(|m| m.slot).collect();
    assert_eq!(reloaded_slots, vec!['a', 'm', 'z']);
    assert_eq!(reloaded.get('m').unwrap().label, "Updated Notes");
    assert_eq!(reloaded.get('m').unwrap().target, "/workspace/notes-v2.md");
    assert!(reloaded.get('c').is_none());
}

#[test]
fn set_validates_slots_and_targets_and_overwrites_case_insensitively() {
    let mut store = MarkStore::new();

    for invalid in [
        '@', '[', '`', '{', '0', '1', '9', '-', '_', ' ', '!', '\n', '中',
    ] {
        assert!(!MarkStore::is_valid_slot(invalid));
        let err = store
            .set(sample_mark(invalid, "Bad", MarkKind::Dir, "/tmp/bad"))
            .unwrap_err();
        assert!(err.to_string().contains("ASCII letter"), "{invalid}: {err}");
    }
    for valid in ['a', 'z', 'A', 'Z'] {
        assert!(MarkStore::is_valid_slot(valid));
    }

    let err = store
        .set(sample_mark('a', "Empty", MarkKind::Dir, "   \t\n  "))
        .unwrap_err();
    assert!(err.to_string().contains("target"), "{err}");
    assert!(store.is_empty());

    let first = store
        .set(sample_mark('A', "First", MarkKind::Dir, "/tmp/first"))
        .unwrap();
    assert_eq!(first.slot, 'a');
    assert_eq!(store.get('a').unwrap().target, "/tmp/first");
    assert_eq!(store.get('A').unwrap().target, "/tmp/first");

    let replaced = store
        .set(sample_mark('a', "Second", MarkKind::File, "/tmp/second.rs"))
        .unwrap();
    assert_eq!(replaced.slot, 'a');
    assert_eq!(replaced.label, "Second");
    assert_eq!(store.len(), 1);
    assert_eq!(store.get('A').unwrap().target, "/tmp/second.rs");
}

#[test]
fn remove_clear_find_slot_and_stacked_chips_behave_deterministically() {
    let mut store = MarkStore::new();
    store
        .set(sample_mark('d', "Dir", MarkKind::Dir, "/tmp/shared"))
        .unwrap();
    store
        .set(sample_mark('b', "Dup", MarkKind::Dir, "/tmp/shared"))
        .unwrap();
    store
        .set(sample_mark(
            'a',
            "Alpha",
            MarkKind::App,
            "/Applications/Alpha.app",
        ))
        .unwrap();
    store
        .set(sample_mark(
            'e',
            "Echo",
            MarkKind::Url,
            "https://example.org",
        ))
        .unwrap();

    assert_eq!(store.find_slot("/tmp/shared"), Some('b'));
    assert_eq!(store.find_slot("  /tmp/shared  "), Some('b'));
    assert_eq!(store.find_slot("https://example.org"), Some('e'));
    assert_eq!(store.find_slot("/tmp/missing"), None);
    assert_eq!(store.find_slot("   "), None);

    let chips_two: Vec<char> = store.stacked_chips(2).into_iter().map(|m| m.slot).collect();
    assert_eq!(chips_two, vec!['a', 'b']);
    assert!(store.stacked_chips(0).is_empty());
    assert_eq!(store.stacked_chips(10).len(), 4);

    let removed = store.remove('B').unwrap();
    assert_eq!(removed.slot, 'b');
    assert_eq!(store.find_slot("/tmp/shared"), Some('d'));
    assert!(store.remove('b').is_none());
    assert!(store.remove('1').is_none());

    store.clear();
    assert!(store.is_empty());
    assert!(store.list().is_empty());
}

#[test]
fn load_resilience_backs_up_corrupt_json_and_handles_bare_array_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = MarkStore::file_path(dir.path());
    let backup = corrupt_backup_path(&path);

    std::fs::write(&path, b"{corrupt json").unwrap();
    assert!(MarkStore::load(dir.path()).is_empty());
    assert_eq!(std::fs::read(&backup).unwrap(), b"{corrupt json");
    assert!(!path.exists());

    std::fs::write(&path, b"   \n\t ").unwrap();
    assert!(MarkStore::load(dir.path()).is_empty());
    assert_eq!(std::fs::read(&backup).unwrap(), b"   \n\t ");

    let bare = r#"[
        {"slot": "K", "label": "Repo", "kind": "dir", "target": "/workspace/repo"}
    ]"#;
    std::fs::write(&path, bare).unwrap();
    let loaded_bare = MarkStore::load(dir.path());
    assert_eq!(loaded_bare.len(), 1);
    let k = loaded_bare.get('k').unwrap();
    assert_eq!(k.slot, 'k');
    assert_eq!(k.label, "Repo");
    assert_eq!(k.target, "/workspace/repo");
    assert_eq!(k.icon_key, "");
    assert_eq!(k.pinned_at_ms, 0);

    let messy = r#"{
        "version": 1,
        "marks": [
            {"slot": "B", "label": " Old ", "kind": "dir", "target": " /tmp/old "},
            {"slot": "b", "label": " New ", "kind": "dir", "target": " /tmp/new "},
            {"slot": "9", "label": "Bad Slot", "kind": "file", "target": "/tmp/nope"},
            {"slot": "c", "label": "Empty Target", "kind": "url", "target": "   "},
            {"slot": "A", "label": "Keep", "kind": "app", "target": "/Applications/Keep.app"}
        ]
    }"#;
    std::fs::write(&path, messy).unwrap();

    let loaded = MarkStore::load(dir.path());
    let slots: Vec<char> = loaded.list().into_iter().map(|m| m.slot).collect();
    assert_eq!(slots, vec!['a', 'b']);
    assert_eq!(loaded.get('b').unwrap().label, "New");
    assert_eq!(loaded.get('b').unwrap().target, "/tmp/new");
    assert_eq!(loaded.get('a').unwrap().label, "Keep");
}

#[test]
fn bounded_reads_and_atomic_persistence_guard_oversized_and_symlink_files() {
    let dir = tempfile::tempdir().unwrap();
    let oversized = dir.path().join("big.json");
    std::fs::write(&oversized, vec![b'x'; 2048]).unwrap();

    let err = read_bounded_bytes(&oversized, 1024).unwrap_err();
    assert!(err.to_string().contains("exceeds maximum size"), "{err}");

    assert!(matches!(
        read_store_file(&oversized, 1024),
        StoreFileRead::CorruptOrOversized
    ));
    assert!(!oversized.exists());
    assert_eq!(
        std::fs::read(corrupt_backup_path(&oversized))
            .unwrap()
            .len(),
        2048
    );

    #[cfg(unix)]
    {
        let outside = dir.path().join("outside.json");
        std::fs::write(&outside, b"keep-safe").unwrap();
        let cfg_dir = dir.path().join("cfg");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        let linked = MarkStore::file_path(&cfg_dir);
        std::os::unix::fs::symlink(&outside, &linked).unwrap();

        let mut store = MarkStore::new();
        store
            .set(sample_mark('a', "Work", MarkKind::Dir, "/workspace"))
            .unwrap();
        let save_err = store.save(&cfg_dir).unwrap_err();
        assert!(save_err.to_string().contains("symlink"), "{save_err}");
        assert_eq!(std::fs::read(&outside).unwrap(), b"keep-safe");
    }
}
