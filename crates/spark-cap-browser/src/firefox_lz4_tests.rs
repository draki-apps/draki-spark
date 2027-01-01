//! Cross-platform unit tests for Mozilla `mozLz40\0` LZ4 decompression and Firefox `sessionstore`.

use crate::firefox_lz4::{
    MOZLZ4_MAGIC, MozLz4Error, active_tab_from_list, collect_tabs_from_profiles_dir,
    decompress_mozlz4, decompress_mozlz4_with_limit, parse_firefox_sessionstore_json,
};

fn wrap_mozlz4_literals(payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(16 + payload.len() + payload.len() / 255);
    buf.extend_from_slice(MOZLZ4_MAGIC);
    buf.extend_from_slice(&(u32::try_from(payload.len()).unwrap()).to_le_bytes());
    if payload.is_empty() {
        return buf;
    }
    if payload.len() < 15 {
        buf.push((payload.len() as u8) << 4);
    } else {
        buf.push(0xf0);
        let mut rem = payload.len() - 15;
        while rem >= 255 {
            buf.push(255);
            rem -= 255;
        }
        buf.push(rem as u8);
    }
    buf.extend_from_slice(payload);
    buf
}

#[test]
fn mozlz4_decompresses_literals_backrefs_overlapping_rle_and_long_runs() {
    // Empty 0-byte payload.
    let empty = wrap_mozlz4_literals(b"");
    assert_eq!(decompress_mozlz4(&empty).unwrap(), b"");

    // Multi-block literal (> 270 bytes exercises `15 + 255 + rem` varint length).
    let long_json = "x".repeat(620);
    let wrapped = wrap_mozlz4_literals(long_json.as_bytes());
    let out = decompress_mozlz4(&wrapped).unwrap();
    assert_eq!(out, long_json.as_bytes());

    // Sequence 1: 4 literals "Rust" + non-overlapping match (offset=4, match_len=4 -> "RustRust")
    // Sequence 2: 1 literal "!" + overlapping RLE match (offset=1, match_len=5 -> "!!!!!!")
    // Sequence 3 (final, no match): 2 literals "OK"
    // Expected output: "RustRust!!!!!!OK" (16 bytes).
    let mut block = Vec::new();
    block.extend_from_slice(MOZLZ4_MAGIC);
    block.extend_from_slice(&16u32.to_le_bytes());
    // Seq 1: token = (4 << 4) | (4 - 4) = 0x40, literals = "Rust", offset = 4 LE
    block.push(0x40);
    block.extend_from_slice(b"Rust");
    block.extend_from_slice(&4u16.to_le_bytes());
    // Seq 2: token = (1 << 4) | (5 - 4) = 0x11, literal = "!", offset = 1 LE (overlap!)
    block.push(0x11);
    block.push(b'!');
    block.extend_from_slice(&1u16.to_le_bytes());
    // Seq 3 (final): token = (2 << 4) | 0 = 0x20, literals = "OK"
    block.push(0x20);
    block.extend_from_slice(b"OK");

    let decoded = decompress_mozlz4(&block).unwrap();
    assert_eq!(std::str::from_utf8(&decoded).unwrap(), "RustRust!!!!!!OK");
}

#[test]
fn mozlz4_rejects_bad_magic_truncated_corrupt_offsets_and_oversized_caps() {
    assert_eq!(decompress_mozlz4(b"short"), Err(MozLz4Error::TooShort));

    let mut bad_magic = b"badLz40\0".to_vec();
    bad_magic.extend_from_slice(&4u32.to_le_bytes());
    assert_eq!(
        decompress_mozlz4(&bad_magic),
        Err(MozLz4Error::InvalidMagic)
    );

    // Oversized uncompressed size header rejected before allocation.
    let mut oversized = MOZLZ4_MAGIC.to_vec();
    oversized.extend_from_slice(&(1024u32).to_le_bytes());
    oversized.push(0x10);
    oversized.push(b'a');
    assert_eq!(
        decompress_mozlz4_with_limit(&oversized, 512),
        Err(MozLz4Error::OutputTooLarge {
            declared: 1024,
            limit: 512,
        })
    );

    // Truncated literal payload.
    let mut truncated_lit = MOZLZ4_MAGIC.to_vec();
    truncated_lit.extend_from_slice(&10u32.to_le_bytes());
    truncated_lit.push(0x80); // claims 8 literals, provides 3
    truncated_lit.extend_from_slice(b"abc");
    assert_eq!(
        decompress_mozlz4(&truncated_lit),
        Err(MozLz4Error::TruncatedInput)
    );

    // Truncated match offset (1 byte remaining after literals instead of 2).
    let mut truncated_offset = MOZLZ4_MAGIC.to_vec();
    truncated_offset.extend_from_slice(&8u32.to_le_bytes());
    truncated_offset.push(0x20);
    truncated_offset.extend_from_slice(b"ab");
    truncated_offset.push(0x01); // half an offset!
    assert_eq!(
        decompress_mozlz4(&truncated_offset),
        Err(MozLz4Error::TruncatedInput)
    );

    // Corrupt zero offset (`offset == 0`).
    let mut zero_offset = MOZLZ4_MAGIC.to_vec();
    zero_offset.extend_from_slice(&8u32.to_le_bytes());
    zero_offset.push(0x20);
    zero_offset.extend_from_slice(b"ab");
    zero_offset.extend_from_slice(&0u16.to_le_bytes());
    zero_offset.push(0x00);
    assert_eq!(
        decompress_mozlz4(&zero_offset),
        Err(MozLz4Error::InvalidOffset)
    );

    // Corrupt out-of-bounds back-reference (`offset > out.len()`).
    let mut oob_offset = MOZLZ4_MAGIC.to_vec();
    oob_offset.extend_from_slice(&8u32.to_le_bytes());
    oob_offset.push(0x20);
    oob_offset.extend_from_slice(b"ab");
    oob_offset.extend_from_slice(&99u16.to_le_bytes());
    oob_offset.push(0x00);
    assert_eq!(
        decompress_mozlz4(&oob_offset),
        Err(MozLz4Error::InvalidOffset)
    );

    // Output overflow (stream expands past declared header length).
    let mut overflow = MOZLZ4_MAGIC.to_vec();
    overflow.extend_from_slice(&2u32.to_le_bytes());
    overflow.push(0x40);
    overflow.extend_from_slice(b"abcd");
    assert_eq!(
        decompress_mozlz4(&overflow),
        Err(MozLz4Error::OutputOverflow)
    );

    // Header claims 10 bytes, valid LZ4 block only produces 4 bytes.
    let mut short_out = MOZLZ4_MAGIC.to_vec();
    short_out.extend_from_slice(&10u32.to_le_bytes());
    short_out.push(0x40);
    short_out.extend_from_slice(b"abcd");
    assert_eq!(
        decompress_mozlz4(&short_out),
        Err(MozLz4Error::LengthMismatch {
            expected: 10,
            actual: 4,
        })
    );
}

#[test]
fn extracts_firefox_sessionstore_tabs_and_scans_recovery_and_previous_profiles() {
    let session_json = r#"{
        "version": ["sessionrestore", 1],
        "selectedWindow": 2,
        "windows": [
            {
                "selected": 1,
                "tabs": [
                    {
                        "entries": [
                            {"url": "https://example.com", "title": "Old Entry"},
                            {"url": "https://doc.rust-lang.org", "title": "Rust Book\n"}
                        ],
                        "index": 2
                    },
                    {
                        "entries": [{"url": "https://crates.io", "title": "Hidden"}],
                        "index": 1,
                        "hidden": true
                    }
                ]
            },
            {
                "selected": 2,
                "tabs": [
                    {
                        "entries": [{"url": "about:blank", "title": "New Tab"}],
                        "index": 1
                    },
                    {
                        "entries": [{"url": "https://docs.rs/tokio", "title": "Tokio — 异步"}],
                        "index": 1
                    }
                ]
            }
        ],
        "_closedWindows": []
    }"#;

    let tabs = parse_firefox_sessionstore_json(session_json);
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].browser_id, "firefox");
    assert_eq!(tabs[0].browser_name, "Firefox");
    assert_eq!(tabs[0].bundle_id, "org.mozilla.firefox");
    assert_eq!(tabs[0].window_index, 1);
    assert_eq!(tabs[0].tab_index, 1);
    assert!(!tabs[0].is_active);
    assert_eq!(tabs[0].title, "Rust Book");
    assert_eq!(tabs[0].url, "https://doc.rust-lang.org");

    // Window 2 had tab 1 = about:blank (skipped) and tab 2 = selected!
    assert_eq!(tabs[1].window_index, 2);
    assert_eq!(tabs[1].tab_index, 1);
    assert!(tabs[1].is_active);
    assert_eq!(tabs[1].title, "Tokio — 异步");
    assert_eq!(tabs[1].url, "https://docs.rs/tokio");

    let active = active_tab_from_list(tabs.clone()).unwrap();
    assert_eq!(active.bundle_id, "org.mozilla.firefox");
    assert_eq!(active.url, "https://docs.rs/tokio");

    // Verify filesystem profile discovery (`previous.jsonlz4` fallback vs `recovery.jsonlz4` priority).
    let root = tempfile::tempdir().unwrap();
    let prof = root.path().join("abc123.default-release");
    let backups = prof.join("sessionstore-backups");
    std::fs::create_dir_all(&backups).unwrap();

    let prev_json = r#"{"selectedWindow":1,"windows":[{"selected":1,"tabs":[{"entries":[{"url":"https://crates.io","title":"Previous"}],"index":1}]}]}"#;
    std::fs::write(
        backups.join("previous.jsonlz4"),
        wrap_mozlz4_literals(prev_json.as_bytes()),
    )
    .unwrap();

    // When `allow_previous` is false (browser closed), previous.jsonlz4 is skipped.
    assert!(collect_tabs_from_profiles_dir(root.path(), false).is_empty());
    // When `allow_previous` is true (browser running right after launch), previous.jsonlz4 is read.
    let from_prev = collect_tabs_from_profiles_dir(root.path(), true);
    assert_eq!(from_prev.len(), 1);
    assert_eq!(from_prev[0].title, "Previous");

    // Once `recovery.jsonlz4` exists, it takes priority over `previous.jsonlz4`.
    std::fs::write(
        backups.join("recovery.jsonlz4"),
        wrap_mozlz4_literals(session_json.as_bytes()),
    )
    .unwrap();
    let from_recovery = collect_tabs_from_profiles_dir(root.path(), false);
    assert_eq!(from_recovery.len(), 2);
    assert_eq!(from_recovery[1].url, "https://docs.rs/tokio");
}
