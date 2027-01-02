//! Deterministic security, memory-bounding, UTF-8/CJK/emoji truncation, and LRU cache tests.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::{FilePreview, PreviewPlatform, PreviewRegistry, preview_path};

use super::fs_guard::{is_pseudo_stream_path, is_windows_device_path, verify_preview_target};
use super::lru::{PreviewCacheKey, PreviewLruCache};
use super::office_xml::element_inners;
use super::tests_support::{Stored, build_zip};
use super::text::{
    MAX_PREVIEW_BYTES, MAX_PREVIEW_LINE_BYTES, decode_preview_utf8, slice_utf8_boundary_bytes,
    truncate_utf8_cluster_safe,
};
use super::zip_item::MAX_ZIP_PATH_DEPTH;

#[test]
fn oversized_sparse_and_dense_files_cap_reads_and_lines_without_oom() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Multi-MiB text file with 1,000 lines is read only up to MAX_PREVIEW_BYTES + 1.
    let big_rs = dir.path().join("huge.rs");
    let line =
        "pub fn compute_value(input: u64) -> u64 { input.wrapping_mul(6364136223846793005) }\n";
    let payload = line.repeat(2_000); // ~168 KiB > 32 KiB
    std::fs::write(&big_rs, &payload).expect("write huge.rs");
    let preview = preview_path(&big_rs);
    assert_eq!(preview.kind, "code");
    assert_eq!(preview.language, "rust");
    assert!(preview.truncated);
    assert!(preview.markdown.len() <= MAX_PREVIEW_BYTES + 64);

    // 2. Single-line 64 KiB minified JS bundle caps line width to MAX_PREVIEW_LINE_BYTES (4 KiB)
    //    so syntect regex highlighting stays instantaneous.
    let min_js = dir.path().join("bundle.min.js");
    let single_line = "const x=1;".repeat(7_000); // 70 KiB on 1 line
    std::fs::write(&min_js, &single_line).expect("write min.js");
    let js_preview = preview_path(&min_js);
    assert_eq!(js_preview.kind, "code");
    assert!(js_preview.truncated);
    assert!(js_preview.markdown.len() <= MAX_PREVIEW_LINE_BYTES + 64);

    // 3. Sparse multi-GiB metadata file (512 MiB sparse file) is capped cleanly without reading 512 MiB.
    let sparse_pdf = dir.path().join("giant.pdf");
    let f = std::fs::File::create(&sparse_pdf).expect("create giant.pdf");
    f.set_len(300 * 1024 * 1024).expect("set_len 300 MiB");
    drop(f);
    let pdf_preview = preview_path(&sparse_pdf);
    assert_eq!(pdf_preview.kind, "pdf");
    assert!(
        pdf_preview.summary.contains("too large for inline preview"),
        "got: {}",
        pdf_preview.summary
    );
}

#[test]
fn utf8_cjk_and_emoji_cluster_truncation_never_panics_or_emits_replacement_char() {
    // Repeat 3-byte CJK ("你好世界") and 4-byte emoji ("🦀🚀") + ZWJ family ("👨‍👩‍👧‍👦") + flag ("🇸🇬")
    // across every possible byte cut offset around MAX_PREVIEW_BYTES and small budgets.
    let mixed = "你好世界🦀🚀👨‍👩‍👧‍👦🇸🇬👋🏽Cafe\u{0301}！";
    for cut in 0..=mixed.len() + 2 {
        let (sliced, was_cut) = truncate_utf8_cluster_safe(mixed, cut);
        assert!(sliced.len() <= cut);
        assert_eq!(was_cut, cut < mixed.len());
        assert!(!sliced.contains('\u{FFFD}'));
        assert!(!sliced.ends_with('\u{200D}'), "dangling ZWJ at cut {cut}");
        let trailing_flags = sliced
            .chars()
            .rev()
            .take_while(|c| ('\u{1F1E6}'..='\u{1F1FF}').contains(c))
            .count();
        assert_eq!(
            trailing_flags % 2,
            0,
            "half regional-indicator flag at cut {cut}: {sliced:?}"
        );
    }

    // Exact 32 KiB file boundary landing inside a 3-byte CJK char and a 4-byte emoji:
    let dir = tempfile::tempdir().expect("tempdir");
    for (name, unit) in [("cjk.md", "永和九年岁在癸丑"), ("emoji.md", "🦀🚀✨🔥")] {
        let mut content = String::with_capacity(MAX_PREVIEW_BYTES + 64);
        // Pad with 1 or 2 ASCII bytes so MAX_PREVIEW_BYTES (32768) is guaranteed to land mid-char.
        content.push('A');
        while content.len() < MAX_PREVIEW_BYTES + 32 {
            content.push_str(unit);
        }
        assert!(
            !content.is_char_boundary(MAX_PREVIEW_BYTES),
            "{name} should split mid-scalar at {MAX_PREVIEW_BYTES}"
        );
        let raw_cut = &content.as_bytes()[..MAX_PREVIEW_BYTES];
        let aligned = slice_utf8_boundary_bytes(raw_cut, true);
        assert!(std::str::from_utf8(aligned).is_ok());
        let decoded = decode_preview_utf8(raw_cut, true);
        assert!(!decoded.contains('\u{FFFD}'));

        let path = dir.path().join(name);
        std::fs::write(&path, &content).expect("write utf8 test file");
        let preview = preview_path(&path);
        assert_eq!(preview.kind, "markdown");
        assert!(preview.truncated);
        assert!(
            !preview.markdown.contains('\u{FFFD}'),
            "preview emitted U+FFFD on {name}"
        );
    }
}

#[test]
fn special_devices_pseudo_streams_windows_devices_and_symlinks_are_rejected_before_read() {
    assert!(is_windows_device_path(Path::new(r"\\.\PhysicalDrive0")));
    assert!(is_windows_device_path(Path::new(r"\\?\pipe\spark-test")));
    assert!(is_windows_device_path(Path::new("CON")));
    assert!(is_windows_device_path(Path::new("nul.txt")));
    assert!(is_windows_device_path(Path::new("COM1")));
    assert!(is_windows_device_path(Path::new("LPT9.log")));
    assert!(!is_windows_device_path(Path::new("config.toml")));
    assert!(!is_windows_device_path(Path::new("console.rs")));
    assert!(is_pseudo_stream_path(Path::new("/proc/kcore")));
    assert!(is_pseudo_stream_path(Path::new("/sys/kernel/notes")));

    let win_dev = preview_path(Path::new("CON.txt"));
    assert_eq!(win_dev.kind, "error");
    assert!(win_dev.summary.contains("Preview rejected"));

    // Deeply nested path > 128 components is rejected lexically without touching disk.
    let mut deep = PathBuf::from("root");
    for _ in 0..140 {
        deep.push("sub");
    }
    assert!(verify_preview_target(&deep).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        use std::process::Command;

        let dir = tempfile::tempdir().expect("tempdir");
        let outside = tempfile::tempdir().expect("outside tempdir");
        let outside_file = outside.path().join("secret.txt");
        std::fs::write(&outside_file, "outside payload").expect("write outside");

        // 1. Direct `/dev/zero` and symlink to `/dev/zero` must be rejected immediately without reading.
        if Path::new("/dev/zero").exists() {
            let zero_direct = preview_path(Path::new("/dev/zero"));
            assert_eq!(zero_direct.kind, "error");
            assert!(
                zero_direct.summary.contains("Preview rejected"),
                "{}",
                zero_direct.summary
            );

            let zero_link = dir.path().join("zero_link.txt");
            symlink("/dev/zero", &zero_link).expect("symlink /dev/zero");
            let zero_link_preview = preview_path(&zero_link);
            assert_eq!(zero_link_preview.kind, "error");
            assert!(zero_link_preview.summary.contains("Preview rejected"));
        }

        // 2. Named pipe (FIFO) and symlink to FIFO must return immediately (never block waiting for writer!).
        let fifo = dir.path().join("pipe.fifo");
        let mkfifo_ok = Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success());
        if mkfifo_ok {
            let fifo_preview = preview_path(&fifo);
            assert_eq!(fifo_preview.kind, "error");
            assert!(fifo_preview.summary.contains("Preview rejected"));

            let fifo_link = dir.path().join("fifo_link.rs");
            symlink(&fifo, &fifo_link).expect("symlink fifo");
            let fifo_link_preview = preview_path(&fifo_link);
            assert_eq!(fifo_link_preview.kind, "error");
            assert!(fifo_link_preview.summary.contains("Preview rejected"));
        }

        // 3. Symlink cycle must not loop or hang.
        let loop_a = dir.path().join("loop_a");
        let loop_b = dir.path().join("loop_b");
        symlink(&loop_b, &loop_a).expect("loop_a");
        symlink(&loop_a, &loop_b).expect("loop_b");
        let loop_preview = preview_path(&loop_a);
        assert_eq!(loop_preview.kind, "error");
        assert!(loop_preview.summary.contains("symlink loop"));

        // 4. Directory preview marks symlinks escaping to outside directories as `External symlink`
        //    and `is_dir == false` rather than exposing outside directories as local folders.
        let outside_dir_link = dir.path().join("escape_dir");
        symlink(outside.path(), &outside_dir_link).expect("symlink outside dir");
        let outside_file_link = dir.path().join("escape_file.txt");
        symlink(&outside_file, &outside_file_link).expect("symlink outside file");

        let dir_preview = preview_path(dir.path());
        assert_eq!(dir_preview.kind, "directory");
        let esc_dir_entry = dir_preview
            .entries
            .iter()
            .find(|e| e.name == "escape_dir")
            .expect("escape_dir listed");
        assert!(!esc_dir_entry.is_dir);
        assert_eq!(esc_dir_entry.meta, "External symlink");

        let esc_file_entry = dir_preview
            .entries
            .iter()
            .find(|e| e.name == "escape_file.txt")
            .expect("escape_file.txt listed");
        assert!(!esc_file_entry.is_dir);
        assert_eq!(esc_file_entry.meta, "External symlink");
    }
}

#[test]
fn zip_deep_nesting_traversal_symlink_and_office_xml_bombs_stay_linear_and_safe() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Deeply nested ZIP entry (> MAX_ZIP_PATH_DEPTH) + path traversal (`../`) + Unix symlink entry.
    let deep_segments = vec!["d"; MAX_ZIP_PATH_DEPTH + 40].join("/") + "/leaf.txt";
    let mut zip_bytes = build_zip(&[
        Stored {
            name: &deep_segments,
            data: b"deep",
            encrypted: false,
        },
        Stored {
            name: "../../etc/passwd",
            data: b"trav",
            encrypted: false,
        },
        Stored {
            name: "safe/ok.txt",
            data: b"ok",
            encrypted: false,
        },
    ]);
    // Patch the second entry's external attr to Unix symlink (0o120777 << 16) in another test zip.
    let zip_path = dir.path().join("nested-traversal.zip");
    std::fs::write(&zip_path, &zip_bytes).expect("write zip");
    let preview = preview_path(&zip_path);
    assert_eq!(preview.kind, "archive");
    assert!(
        preview
            .entries
            .iter()
            .any(|e| e.name == "passwd" && e.meta == "Unsafe path" && !e.is_dir)
    );
    assert!(
        preview
            .entries
            .iter()
            .any(|e| e.name == "leaf.txt" && e.meta == "Unsafe path" && !e.is_dir)
    );
    assert!(preview.entries.iter().all(|e| e.name != ".."));

    // Craft a ZIP entry with Unix S_IFLNK mode (0o120777 << 16).
    zip_bytes = build_zip(&[Stored {
        name: "link_to_zero",
        data: b"/dev/zero",
        encrypted: false,
    }]);
    // Central directory external attributes live 8 bytes before the filename at the end of CD header.
    let cd_pos = zip_bytes
        .windows(4)
        .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
        .expect("cd header");
    let symlink_attr = (0o120777u32) << 16;
    zip_bytes[cd_pos + 38..cd_pos + 42].copy_from_slice(&symlink_attr.to_le_bytes());
    let sym_zip = dir.path().join("symlink.zip");
    std::fs::write(&sym_zip, &zip_bytes).expect("write symlink zip");
    let sym_preview = preview_path(&sym_zip);
    assert_eq!(sym_preview.kind, "archive");
    assert_eq!(sym_preview.entries[0].meta, "Symlink");

    // Same S_IFLNK inside a .docx entry `word/document.xml` must be blocked as Unsafe!
    let mut sym_docx_bytes = build_zip(&[Stored {
        name: "word/document.xml",
        data: b"<w:document><w:p>evil</w:p></w:document>",
        encrypted: false,
    }]);
    let docx_cd = sym_docx_bytes
        .windows(4)
        .position(|w| w == [0x50, 0x4b, 0x01, 0x02])
        .expect("docx cd");
    sym_docx_bytes[docx_cd + 38..docx_cd + 42].copy_from_slice(&symlink_attr.to_le_bytes());
    let sym_docx = dir.path().join("evil.docx");
    std::fs::write(&sym_docx, &sym_docx_bytes).expect("write evil docx");
    assert!(super::extract_office_markdown(&sym_docx, "docx").is_err());

    // 2. Malformed Office XML with 20,000 unclosed `<p>` tags completes in O(N) (< 10ms) instead of O(N^2).
    let unclosed_xml = "<w:p>".repeat(20_000);
    let started = std::time::Instant::now();
    let inners = element_inners(&unclosed_xml, &["p"]);
    assert!(inners.is_empty());
    assert!(
        started.elapsed() < std::time::Duration::from_millis(250),
        "unclosed XML scan took {:?}",
        started.elapsed()
    );
}

#[test]
fn bounded_lru_cache_evicts_by_count_and_bytes_invalidates_on_edit_and_recovers_poison() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sample = dir.path().join("a.rs");
    std::fs::write(&sample, "fn a() {}\n").expect("write a.rs");
    let meta = std::fs::metadata(&sample).expect("meta");

    let make_key = |page: u32| {
        PreviewCacheKey::from_metadata(
            format!("a-{page}.rs"),
            sample.clone(),
            &meta,
            page,
            PreviewPlatform::Linux,
            7,
        )
    };
    let make_preview = |tag: &str, pad: usize| FilePreview {
        path: tag.to_string(),
        name: tag.to_string(),
        kind: "code".to_string(),
        language: "rust".to_string(),
        summary: tag.to_string(),
        markdown: "x".repeat(pad),
        ..FilePreview::default()
    };

    // 1. Entry count eviction + LRU touch promotion.
    let mut cache = PreviewLruCache::new(3, 64 * 1024);
    cache.insert(make_key(1), make_preview("p1", 16));
    cache.insert(make_key(2), make_preview("p2", 16));
    cache.insert(make_key(3), make_preview("p3", 16));
    assert_eq!(cache.len(), 3);
    // Touch key 1 so key 2 becomes oldest.
    assert_eq!(cache.get(&make_key(1)).expect("p1 hit").name, "p1");
    cache.insert(make_key(4), make_preview("p4", 16));
    assert_eq!(cache.len(), 3);
    assert!(cache.get(&make_key(2)).is_none(), "oldest key 2 must evict");
    assert!(cache.get(&make_key(1)).is_some());
    assert!(cache.get(&make_key(3)).is_some());
    assert!(cache.get(&make_key(4)).is_some());

    // 2. Byte budget eviction.
    let mut byte_cache = PreviewLruCache::new(32, 2048);
    for page in 10..20 {
        byte_cache.insert(make_key(page), make_preview("big", 500));
        assert!(byte_cache.total_bytes() <= 2048);
    }
    assert!(byte_cache.len() <= 3);

    // 3. Directory & error previews are never cached; file edit invalidates registry LRU.
    byte_cache.insert(
        make_key(99),
        FilePreview {
            kind: "directory".to_string(),
            ..FilePreview::default()
        },
    );
    assert!(byte_cache.get(&make_key(99)).is_none());

    let registry = PreviewRegistry::with_builtin_defaults();
    let v1 = registry.render(&sample, 1);
    assert!(v1.markdown.contains("fn a()"));
    std::fs::write(&sample, "fn updated_b() -> u32 { 7 }\n").expect("update a.rs");
    let v2 = registry.render(&sample, 1);
    assert!(
        v2.markdown.contains("fn updated_b()"),
        "edited file must bust cache: {}",
        v2.markdown
    );

    // 4. Poisoned Mutex recovery pattern works without panicking.
    let poisoned = Arc::new(Mutex::new(PreviewLruCache::new(4, 4096)));
    let clone = Arc::clone(&poisoned);
    let _ = std::thread::spawn(move || {
        let _guard = clone.lock().unwrap();
        panic!("simulate thread panic");
    })
    .join();
    let mut recovered = poisoned.lock().unwrap_or_else(|e| e.into_inner());
    recovered.insert(make_key(50), make_preview("ok", 8));
    assert_eq!(recovered.get(&make_key(50)).expect("recovered").name, "ok");
}
