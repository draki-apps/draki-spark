use super::ClipboardStore;
use super::hash::{content_hash, sha256_hex};
use crate::model::{ItemAction, ItemKind, SearchItem};

fn entry_id(item: &SearchItem) -> i64 {
    item.id
        .strip_prefix("clipboard:")
        .and_then(|id| id.parse().ok())
        .unwrap_or_else(|| panic!("unexpected clipboard id {}", item.id))
}

fn contains_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.windows(10).any(|window| {
        window[0].is_ascii_digit()
            && window[1].is_ascii_digit()
            && window[2].is_ascii_digit()
            && window[3].is_ascii_digit()
            && window[4] == b'-'
            && window[5].is_ascii_digit()
            && window[6].is_ascii_digit()
            && window[7] == b'-'
            && window[8].is_ascii_digit()
            && window[9].is_ascii_digit()
    })
}

#[test]
fn ignores_blank_and_password_managers_and_dedups_by_hash() -> anyhow::Result<()> {
    let store = ClipboardStore::open_in_memory()?;
    assert!(!store.record("   \n\t", None)?);
    assert!(!store.record("", Some("Notes"))?);
    for app in ClipboardStore::default_excluded_apps() {
        assert!(!store.record("secret", Some(app))?);
        assert!(!store.record("secret", Some(&app.to_ascii_uppercase()))?);
    }
    assert!(!store.record("secret", Some("1Password 7"))?);
    assert!(!store.record("secret", Some("lastpass-helper"))?);
    assert_eq!(store.count()?, 0);

    assert!(store.record("Hello", Some("Notes"))?);
    assert!(store.record("Other", Some("Safari"))?);
    assert!(store.record("Hello", Some("TextEdit"))?);
    assert_eq!(store.count()?, 2);

    let items = store.search("", 10)?;
    assert_eq!(items[0].preview_text.as_deref(), Some("Hello"));
    assert_eq!(items[0].subtitle, "TextEdit");
    assert_eq!(items[1].preview_text.as_deref(), Some("Other"));
    Ok(())
}

#[test]
fn search_is_case_insensitive_and_pins_sort_first() -> anyhow::Result<()> {
    let store = ClipboardStore::open_in_memory()?;
    assert!(store.record("Hello World", None)?);
    assert!(store.record("second line\nmore", Some("Notes"))?);
    let items = store.search("HELLO", 10)?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, ItemKind::Clipboard);
    assert_eq!(items[0].icon_key, "clipboard");
    assert_eq!(items[0].preview_text.as_deref(), Some("Hello World"));
    assert_eq!(items[0].title, "Hello World");
    match &items[0].primary_action {
        ItemAction::PasteText { text } => assert_eq!(text, "Hello World"),
        other => panic!("unexpected primary action {other:?}"),
    }
    assert!(matches!(
        &items[0].secondary_actions[0].action,
        ItemAction::CopyText { text } if text == "Hello World"
    ));

    let multiline = store.search("second", 10)?;
    assert_eq!(multiline[0].title, "second line");
    assert_eq!(
        multiline[0].preview_text.as_deref(),
        Some("second line\nmore")
    );

    let older_id = entry_id(&store.search("Hello", 1)?[0]);
    assert!(store.toggle_pin(older_id)?);
    assert!(!store.toggle_pin(older_id)?);
    assert!(store.toggle_pin(older_id)?);
    assert!(store.record("newest", None)?);
    let ordered = store.search("", 10)?;
    assert_eq!(ordered[0].preview_text.as_deref(), Some("Hello World"));
    assert_eq!(ordered[0].badge.as_deref(), Some("Pinned"));
    assert!(ordered[0].score > ordered[1].score);
    store.delete(entry_id(&ordered[1]))?;
    assert_eq!(store.count()?, 2);
    store.delete(entry_id(&ordered[1]))?;
    store.clear()?;
    assert_eq!(store.count()?, 0);
    assert!(store.toggle_pin(42).is_err());
    Ok(())
}

#[test]
fn like_query_treats_wildcards_literally() -> anyhow::Result<()> {
    let store = ClipboardStore::open_in_memory()?;
    assert!(store.record("100%_done", None)?);
    assert!(store.record("100abdone", None)?);
    let items = store.search("100%_d", 10)?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].preview_text.as_deref(), Some("100%_done"));
    Ok(())
}

#[test]
fn history_cap_keeps_pinned_and_newest_unpinned() -> anyhow::Result<()> {
    let store = ClipboardStore::open_in_memory()?;
    assert!(store.record("clip-0-end", None)?);
    let pinned_id = entry_id(&store.search("clip-0-end", 1)?[0]);
    assert!(store.toggle_pin(pinned_id)?);
    for index in 1..=1001 {
        assert!(store.record(&format!("clip-{index}-end"), None)?);
    }
    assert_eq!(store.count()?, 1001);
    assert_eq!(store.search("clip-0-end", 5)?.len(), 1);
    assert!(store.search("clip-1-end", 5)?.is_empty());
    assert_eq!(store.search("clip-1001-end", 5)?.len(), 1);
    Ok(())
}

#[test]
fn file_database_uses_wal_and_creates_parents() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("nested").join("clips.sqlite");
    let store = ClipboardStore::open(&path)?;
    assert!(store.record("persisted", Some("Notes"))?);
    let mode: String = store
        .lock()
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
    assert_eq!(mode.to_ascii_lowercase(), "wal");
    drop(store);
    let reopened = ClipboardStore::open(&path)?;
    assert_eq!(reopened.count()?, 1);
    assert_eq!(content_hash("same"), content_hash("same"));
    assert_ne!(content_hash("same"), content_hash("different"));
    Ok(())
}

#[test]
fn sha256_matches_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn migrates_legacy_text_database_without_losing_rows() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy.sqlite");
    {
        let conn = rusqlite::Connection::open(&path)?;
        conn.execute_batch(
            "CREATE TABLE clipboard_entries (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                content TEXT NOT NULL,
                content_hash TEXT NOT NULL UNIQUE,
                preview TEXT NOT NULL,
                source_app TEXT,
                pinned INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );",
        )?;
        conn.execute(
            "INSERT INTO clipboard_entries
                (content, content_hash, preview, source_app, pinned, created_at)
             VALUES ('legacy clipboard text', 'legacyhash', 'legacy clipboard text', 'TextEdit', 0, 10)",
            [],
        )?;
    }
    let store = ClipboardStore::open(&path)?;
    assert_eq!(store.count()?, 1);
    let mut names = Vec::new();
    {
        let conn = store.lock();
        let mut stmt = conn.prepare("PRAGMA table_info(clipboard_entries)")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        for row in rows {
            names.push(row?);
        }
    }
    for required in [
        "entry_kind",
        "image_path",
        "image_width",
        "image_height",
        "ocr_text",
    ] {
        assert!(
            names.iter().any(|name| name == required),
            "missing {required} in {names:?}"
        );
    }
    let items = store.search("legacy", 5)?;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, None);
    assert_eq!(
        items[0].preview_text.as_deref(),
        Some("legacy clipboard text")
    );
    match &items[0].primary_action {
        ItemAction::PasteText { text } => assert_eq!(text, "legacy clipboard text"),
        other => panic!("unexpected primary action {other:?}"),
    }
    assert!(store.record("fresh text", Some("Notes"))?);
    drop(store);
    let reopened = ClipboardStore::open(&path)?;
    assert_eq!(reopened.count()?, 2);
    assert_eq!(reopened.search("fresh text", 5)?.len(), 1);
    Ok(())
}

#[test]
fn record_image_dedups_filters_password_managers_and_searches_ocr() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("clips.sqlite");
    let store = ClipboardStore::open(&db)?;
    let secret = b"secret-image-bytes";
    assert!(store.record_image(b"", 1, 1, None, None)?.is_none());
    for app in ClipboardStore::default_excluded_apps() {
        assert!(store.record_image(secret, 2, 2, Some(app), None)?.is_none());
    }
    assert!(
        store
            .record_image(secret, 2, 2, Some("1Password 7"), None)?
            .is_none()
    );
    assert_eq!(store.count()?, 0);
    assert!(!store.image_dir.exists() || std::fs::read_dir(&store.image_dir)?.next().is_none());

    let bytes = b"clipboard-png-payload-v1";
    let id = store
        .record_image(bytes, 32, 16, Some("Preview"), None)?
        .expect("stored image");
    let png = store.image_dir.join(format!("{}.png", sha256_hex(bytes)));
    assert_eq!(std::fs::read(&png)?, bytes);
    assert_eq!(store.count()?, 1);
    let first = &store.search("", 5)?[0];
    assert_eq!(first.title, "Screenshot / Image (32×16)");
    assert_eq!(first.badge.as_deref(), Some("Image"));
    assert_eq!(first.path.as_deref(), Some(png.to_str().unwrap()));
    assert!(first.subtitle.contains("Preview"));
    assert!(first.subtitle.contains("32×16"));
    assert!(
        contains_iso_date(&first.subtitle),
        "subtitle missing YYYY-MM-DD: {}",
        first.subtitle
    );
    assert!(matches!(
        first.primary_action,
        ItemAction::OpenPath { ref path } if path == png.to_str().unwrap()
    ));
    let labels: Vec<_> = first
        .secondary_actions
        .iter()
        .map(|action| action.label.as_str())
        .collect();
    assert!(labels.contains(&"Reveal in Finder"));
    assert!(labels.contains(&"Pin"));
    assert!(!labels.contains(&"Copy OCR Text"));

    let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options()
        .write(true)
        .open(&png)?
        .set_modified(past)?;
    let again = store
        .record_image(bytes, 32, 16, Some("Safari"), Some("   "))?
        .expect("deduped image");
    assert_eq!(again, id);
    assert_eq!(store.count()?, 1);
    assert_eq!(
        std::fs::read_dir(&store.image_dir)?.count(),
        1,
        "duplicate image rewrote or duplicated the png"
    );
    let modified = std::fs::metadata(&png)?.modified()?;
    let delta = modified
        .duration_since(past)
        .unwrap_or_else(|err| err.duration());
    assert!(
        delta < std::time::Duration::from_secs(2),
        "duplicate image rewrote the png"
    );
    assert!(store.search("", 1)?[0].subtitle.contains("Safari"));

    assert!(store.search("报错", 5)?.is_empty());
    store.update_ocr_text(id, "构建报错：缺少符号\n第二行")?;
    let hits = store.search("报错", 5)?;
    assert_eq!(hits.len(), 1);
    assert!(hits[0].title.starts_with("Image · 构建报错"));
    assert_eq!(hits[0].badge.as_deref(), Some("OCR"));
    assert_eq!(hits[0].path.as_deref(), Some(png.to_str().unwrap()));
    let preview = hits[0].preview_text.as_deref().unwrap();
    assert!(preview.contains("构建报错：缺少符号"));
    assert!(preview.contains("第二行"));
    assert!(preview.contains("32×16"));
    match &hits[0].primary_action {
        ItemAction::PasteText { text } => {
            assert!(text.contains("构建报错：缺少符号"));
            assert!(text.contains("第二行"));
        }
        other => panic!("unexpected primary action {other:?}"),
    }
    let labels: Vec<_> = hits[0]
        .secondary_actions
        .iter()
        .map(|action| action.label.as_str())
        .collect();
    assert_eq!(
        labels,
        vec![
            "Paste Image",
            "Copy Image",
            "Pin",
            "Delete",
            "Clear Unpinned",
            "Copy OCR Text",
            "Reveal in Finder",
        ]
    );
    assert!(hits[0].secondary_actions.iter().any(|named| matches!(
        &named.action,
        ItemAction::CopyText { text } if text.contains("报错")
    )));
    assert!(hits[0].secondary_actions.iter().any(|named| matches!(
        &named.action,
        ItemAction::RevealInFinder { path } if path == png.to_str().unwrap()
    )));
    assert!(store.search("Safari", 5)?.len() == 1);
    assert!(store.toggle_pin(id)?);
    assert_eq!(store.search("报错", 1)?[0].badge.as_deref(), Some("Pinned"));
    assert!(store.update_ocr_text(999_999, "nope").is_err());

    assert!(store.record("plain text clip", Some("Notes"))?);
    let text_hits = store.search("plain text", 5)?;
    assert_eq!(text_hits.len(), 1);
    assert_eq!(text_hits[0].path, None);
    assert!(matches!(
        text_hits[0].primary_action,
        ItemAction::PasteText { ref text } if text == "plain text clip"
    ));

    store.delete(id)?;
    assert!(!png.exists());
    assert!(
        store
            .record_image(b"another-image", 4, 4, None, Some("备忘"))?
            .is_some()
    );
    store.clear()?;
    assert_eq!(store.count()?, 0);
    assert!(!store.image_dir.exists() || std::fs::read_dir(&store.image_dir)?.next().is_none());
    Ok(())
}

#[test]
fn image_prune_deletes_unreferenced_png_files() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = ClipboardStore::open(&dir.path().join("clips.sqlite"))?;
    let bytes = |index: u32| format!("image-bytes-{index:05}").into_bytes();
    let path_for = |index: u32| {
        store
            .image_dir
            .join(format!("{}.png", sha256_hex(&bytes(index))))
    };
    let pinned = store
        .record_image(&bytes(0), 1, 1, Some("PinnedApp"), None)?
        .expect("pinned image");
    assert!(store.toggle_pin(pinned)?);
    for index in 1..=1001 {
        assert!(
            store
                .record_image(&bytes(index), 1, 1, None, None)?
                .is_some()
        );
    }
    assert_eq!(store.count()?, 1001);
    assert!(path_for(0).is_file(), "pinned png was deleted");
    assert!(!path_for(1).exists(), "pruned png leaked on disk");
    assert!(path_for(2).is_file());
    assert!(path_for(1001).is_file());
    assert_eq!(store.search("", 1)?[0].id, format!("clipboard:{pinned}"));
    Ok(())
}
