use super::super::*;

#[test]
fn filename_validation_rejects_traversal_control_chars_non_md_and_windows_reserved_names() {
    for valid in [
        "scratchpad.md",
        "2027-01-02.md",
        "周报-2027.md",
        "roadmap.conflict-20270102-110556.md",
    ] {
        validate_note_filename(valid)
            .unwrap_or_else(|err| panic!("expected `{valid}` valid: {err}"));
    }

    let exact_max = format!("{}.md", "a".repeat(252));
    assert_eq!(exact_max.len(), 255);
    validate_note_filename(&exact_max).unwrap();

    let overlong = format!("{}.md", "a".repeat(253));
    let overlong_err = validate_note_filename(&overlong).unwrap_err().to_string();
    assert!(overlong_err.contains("exceeds 255 bytes"), "{overlong_err}");

    for (input, expected_substr) in [
        ("", "cannot be empty"),
        (".md", "must not start with '.'"),
        (".notes-meta.json", "must not start with '.'"),
        (".hidden.md", "must not start with '.'"),
        ("../escape.md", "must not contain '..'"),
        ("bad..name.md", "must not contain '..'"),
        ("trailing..md", "must not contain '..'"),
        ("sub/nested.md", "illegal path or control character"),
        (r"sub\nested.md", "illegal path or control character"),
        ("null\0byte.md", "illegal path or control character"),
        ("line\nbreak.md", "illegal path or control character"),
        ("colon:name.md", "illegal path or control character"),
        ("notes.txt", "must end with `.md`"),
        ("NOTE.MD", "must end with `.md`"),
        ("trailing .md", "invalid stem"),
        ("CON.md", "Windows reserved device name"),
        ("con.md", "Windows reserved device name"),
        ("PRN.md", "Windows reserved device name"),
        ("aux.md", "Windows reserved device name"),
        ("NUL.md", "Windows reserved device name"),
        ("COM1.md", "Windows reserved device name"),
        ("com9.md", "Windows reserved device name"),
        ("LPT1.md", "Windows reserved device name"),
        ("lpt9.md", "Windows reserved device name"),
        (
            "con.conflict-20270102-110556.md",
            "Windows reserved device name",
        ),
    ] {
        let err = validate_note_filename(input).unwrap_err().to_string();
        assert!(
            err.contains(expected_substr),
            "expected `{input:?}` error `{err}` to contain `{expected_substr}`"
        );
    }
}

#[test]
fn daily_date_conflict_filenames_and_tombstone_pruning_respect_bounds() {
    validate_daily_date_ymd("2000-02-29").unwrap();
    validate_daily_date_ymd("2024-02-29").unwrap();
    validate_daily_date_ymd("2027-01-02").unwrap();
    for (bad_date, expected_substr) in [
        ("2027-02-29", "invalid calendar day"),
        ("2100-02-29", "invalid calendar day"),
        ("2027-04-31", "invalid calendar day"),
        ("2027-01-00", "invalid calendar day"),
        ("0000-01-01", "out-of-range year or month"),
        ("2027-13-01", "out-of-range year or month"),
        ("2027-00-10", "out-of-range year or month"),
        ("2027/01/02", "must use YYYY-MM-DD format"),
        ("../2027-01", "must use YYYY-MM-DD format"),
    ] {
        let err = validate_daily_date_ymd(bad_date).unwrap_err().to_string();
        assert!(
            err.contains(expected_substr),
            "expected `{bad_date}` error `{err}` to contain `{expected_substr}`"
        );
    }

    let huge_stem = format!("{}.md", "跨设备笔记同步测试".repeat(12));
    let conflict = format_conflict_filename(&huge_stem, 1_704_067_200_000, None);
    assert!(
        conflict.ends_with(".conflict-20240101-000000.md"),
        "{conflict}"
    );
    assert!(conflict.len() <= 255);
    validate_note_filename(&conflict).unwrap();

    let slug = slugify_note_stem("CON", 1_704_067_200_000);
    assert_eq!(slug, "note-con");
    validate_note_filename(&format!("{slug}.md")).unwrap();

    let now = 5_000_000_000_000_i64;
    let mut meta = NotesMeta::default();
    meta.tombstones.insert(
        "expired.md".to_string(),
        NoteTombstone {
            id: "expired.md".to_string(),
            deleted_at_ms: now - TOMBSTONE_RETENTION_MS - 1,
            last_sha256: None,
        },
    );
    meta.tombstones.insert(
        "fresh.md".to_string(),
        NoteTombstone {
            id: "fresh.md".to_string(),
            deleted_at_ms: now - TOMBSTONE_RETENTION_MS,
            last_sha256: None,
        },
    );
    assert!(meta.prune_expired_tombstones(now));
    assert!(!meta.tombstones.contains_key("expired.md"));
    assert!(meta.tombstones.contains_key("fresh.md"));
}

#[test]
fn sha256_matches_single_and_multi_block_nist_vectors_and_rejects_symlinks_and_non_utf8() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(&[b'a'; 55]),
        "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    assert_eq!(
        sha256_hex(&[b'a'; 64]),
        "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
    );
    assert_eq!(
        sha256_hex(
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
        ),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
    assert_eq!(
        sha256_hex(&vec![b'a'; 1_000_000]),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );

    let bad_dir = tempfile::tempdir().unwrap();
    let bad_store = NotesStore::new(bad_dir.path());
    std::fs::create_dir_all(bad_store.notes_dir().join("folder.md")).unwrap();
    let dir_err = bad_store.get_note("folder.md").unwrap_err().to_string();
    assert!(dir_err.contains("not a regular file"), "{dir_err}");

    std::fs::write(bad_store.notes_dir().join("binary.md"), [0xff, 0xfe, 0x00]).unwrap();
    let utf8_err = bad_store.get_note("binary.md").unwrap_err().to_string();
    assert!(utf8_err.contains("not valid UTF-8"), "{utf8_err}");

    #[cfg(unix)]
    {
        let dir = tempfile::tempdir().unwrap();
        let store = NotesStore::new(dir.path());
        store.save_note("real.md", "# Real\n").unwrap();
        let outside = dir.path().join("outside.md");
        std::fs::write(&outside, "# Secret\n").unwrap();
        std::os::unix::fs::symlink(&outside, store.notes_dir().join("linked.md")).unwrap();

        let read_err = store.get_note("linked.md").unwrap_err().to_string();
        assert!(read_err.contains("symlink"), "{read_err}");
        let write_err = store
            .save_note("linked.md", "overwrite attempt")
            .unwrap_err()
            .to_string();
        assert!(write_err.contains("symlink"), "{write_err}");
        assert_eq!(std::fs::read_to_string(&outside).unwrap(), "# Secret\n");
    }
}
