//! Deterministic tests for OCR image/pixel bounds, special-device/FIFO/symlink guards,
//! subprocess timeout & bounded pipe draining, poison-safe LRU caching, and cross-OS diagnostics.

use std::path::Path;
#[cfg(unix)]
use std::process::Command;
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use super::cache::{OcrCacheKey, OcrResultCache, private_ocr_temp_dir};
#[cfg(unix)]
use super::command_util::output_with_timeout_bounded;
use super::command_util::{normalize_ocr_text, safe_cli_path_arg};
use super::guard::{
    MAX_OCR_IMAGE_BYTES, MAX_OCR_IMAGE_DIMENSION, dimensions_within_ocr_bounds,
    probe_image_dimensions, validate_clipboard_png_bytes, validate_ocr_image_path,
};
use super::portal::relocate_and_cleanup_portal_file;
use super::tests_support::sample_png;
use super::{
    MINIMAL_1X1_PNG, missing_backend_hint_for_os, ocr_backend_available, ocr_backend_diagnostic,
    recognize_text_from_image, unique_png,
};

#[test]
fn image_size_and_pixel_bomb_bounds_reject_oversized_inputs_before_ocr() {
    let dir = tempfile::tempdir().expect("tempdir");

    // 1. Empty file is rejected.
    let empty = dir.path().join("empty.png");
    std::fs::write(&empty, b"").expect("write empty");
    let err_empty = recognize_text_from_image(&empty).unwrap_err().to_string();
    assert!(err_empty.contains("empty"), "got: {err_empty}");

    // 2. Directory path is rejected cleanly.
    assert!(recognize_text_from_image(dir.path()).is_err());

    // 3. Oversized (> 32 MiB) sparse file is rejected without reading 33 MiB into memory.
    let huge = dir.path().join("huge.png");
    let file = std::fs::File::create(&huge).expect("create huge");
    file.set_len(MAX_OCR_IMAGE_BYTES + 1024)
        .expect("set_len > 32 MiB");
    drop(file);
    let err_huge = recognize_text_from_image(&huge).unwrap_err().to_string();
    assert!(
        err_huge.contains("32 MiB") || err_huge.contains("exceeds"),
        "got: {err_huge}"
    );

    // 4. Tiny (< 64 B) PNG/GIF/JPEG pixel bombs exceeding 16384px or 64MP are rejected before backend execution.
    let bomb_png = dir.path().join("pixel-bomb.png");
    std::fs::write(&bomb_png, sample_png(20_000, 20_000)).expect("write bomb png");
    let err_bomb = recognize_text_from_image(&bomb_png)
        .unwrap_err()
        .to_string();
    assert!(
        err_bomb.contains("exceed OCR pixel safety limit"),
        "got: {err_bomb}"
    );

    let mut bomb_gif = b"GIF89a".to_vec();
    bomb_gif.extend_from_slice(&30_000u16.to_le_bytes());
    bomb_gif.extend_from_slice(&30_000u16.to_le_bytes());
    assert_eq!(probe_image_dimensions(&bomb_gif), Some((30_000, 30_000)));
    let gif_path = dir.path().join("bomb.gif");
    std::fs::write(&gif_path, &bomb_gif).expect("write bomb gif");
    assert!(validate_ocr_image_path(&gif_path).is_err());

    // 5. Clipboard PNG validator enforces both byte and pixel limits.
    assert!(validate_clipboard_png_bytes(MINIMAL_1X1_PNG.to_vec()).is_some());
    assert!(validate_clipboard_png_bytes(sample_png(MAX_OCR_IMAGE_DIMENSION + 1, 16)).is_none());
    assert!(!dimensions_within_ocr_bounds(0, 100));
    assert!(!dimensions_within_ocr_bounds(10_000, 10_000)); // 100 MP > 64 MP
    assert!(dimensions_within_ocr_bounds(8_000, 8_000)); // 64 MP exact ceiling
}

#[test]
fn special_devices_fifos_and_symlinks_are_rejected_without_blocking() {
    // Windows reserved device paths rejected across all platforms.
    assert!(recognize_text_from_image(Path::new("CON.png")).is_err());
    assert!(recognize_text_from_image(Path::new(r"\\.\pipe\ocr")).is_err());
    assert!(recognize_text_from_image(Path::new("/proc/kcore")).is_err());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().expect("tempdir");

        if Path::new("/dev/zero").exists() {
            assert!(recognize_text_from_image(Path::new("/dev/zero")).is_err());
            let zero_link = dir.path().join("zero.png");
            symlink("/dev/zero", &zero_link).expect("symlink /dev/zero");
            let err = recognize_text_from_image(&zero_link)
                .unwrap_err()
                .to_string();
            assert!(err.contains("special device"), "got: {err}");
        }

        let fifo = dir.path().join("ocr.fifo");
        if Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success())
        {
            assert!(recognize_text_from_image(&fifo).is_err());
            let fifo_link = dir.path().join("fifo-link.png");
            symlink(&fifo, &fifo_link).expect("symlink fifo");
            assert!(recognize_text_from_image(&fifo_link).is_err());
        }

        let loop_a = dir.path().join("a.png");
        let loop_b = dir.path().join("b.png");
        symlink(&loop_b, &loop_a).expect("loop a");
        symlink(&loop_a, &loop_b).expect("loop b");
        let loop_err = recognize_text_from_image(&loop_a).unwrap_err().to_string();
        assert!(loop_err.contains("symlink"), "got: {loop_err}");
    }
}

#[cfg(unix)]
#[test]
fn subprocess_timeout_kills_hung_child_and_caps_runaway_stdout_stderr_without_deadlock() {
    // 1. Hung child (`sleep 10`) is killed promptly upon 60ms timeout.
    let mut sleeper = Command::new("/bin/sleep");
    sleeper.arg("10");
    let started = std::time::Instant::now();
    let err = output_with_timeout_bounded(&mut sleeper, Duration::from_millis(60), 4096, 4096)
        .expect_err("must time out");
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "kill-on-timeout took {:?}",
        started.elapsed()
    );

    // 2. Runaway stdout/stderr writer (512 KiB emitted to stdout, 128 KiB to stderr)
    //    is capped to 4 KiB / 1 KiB in memory AND finishes cleanly without pipe-full deadlock.
    let mut flood = Command::new("/bin/sh");
    flood.args([
        "-c",
        "head -c 524288 /dev/zero; head -c 131072 /dev/zero >&2",
    ]);
    let bounded =
        output_with_timeout_bounded(&mut flood, Duration::from_secs(3), 4096, 1024).expect("flood");
    assert!(bounded.status.success());
    assert_eq!(bounded.stdout.len(), 4096);
    assert!(bounded.stdout_truncated);
    assert_eq!(bounded.stderr.len(), 1024);
    assert!(bounded.stderr_truncated);
}

#[test]
fn portal_relocate_private_tempdir_and_cli_arg_escaping_are_hardened() {
    assert_eq!(
        safe_cli_path_arg(Path::new("-inject.png")).as_ref(),
        "./-inject.png"
    );
    assert_eq!(
        safe_cli_path_arg(Path::new("normal.png")).as_ref(),
        "normal.png"
    );

    let temp_dir = private_ocr_temp_dir().expect("private ocr temp dir");
    assert!(temp_dir.is_dir());
    let temp_png = unique_png("spark-unit").expect("unique png");
    assert!(temp_png.starts_with(&temp_dir));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::symlink_metadata(&temp_dir)
            .expect("stat private dir")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    // Portal relocation refuses empty/oversized files and symlinks.
    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("dest.png");
    let empty_portal = dir.path().join("empty-portal.png");
    std::fs::write(&empty_portal, b"").expect("write empty");
    assert!(relocate_and_cleanup_portal_file(&empty_portal, &out).is_err());
    assert!(
        !empty_portal.exists(),
        "rejected portal temp file cleaned up"
    );

    #[cfg(unix)]
    {
        let victim = dir.path().join("victim.png");
        std::fs::write(&victim, MINIMAL_1X1_PNG).expect("write victim");
        let sym = dir.path().join("portal-symlink.png");
        std::os::unix::fs::symlink(&victim, &sym).expect("symlink");
        assert!(relocate_and_cleanup_portal_file(&sym, &out).is_err());
        assert!(victim.exists(), "symlink target must remain untouched");
    }
}

#[test]
fn poison_safe_ocr_cache_utf16_normalization_and_cross_os_diagnostics_work() {
    // 1. UTF-8 BOM, CRLF, and UTF-16LE output normalization.
    assert_eq!(
        normalize_ocr_text("\u{feff}  First line \r\n\r\n  中文 OCR 🚀 \r\n".as_bytes()),
        "First line\n中文 OCR 🚀"
    );
    let mut utf16 = vec![0xFF, 0xFE];
    for unit in "Hello\r\nWorld".encode_utf16() {
        utf16.extend_from_slice(&unit.to_le_bytes());
    }
    assert_eq!(normalize_ocr_text(&utf16), "Hello\nWorld");

    // 2. Cross-OS missing-backend diagnostics.
    assert!(missing_backend_hint_for_os("linux").contains("tesseract-ocr"));
    assert!(missing_backend_hint_for_os("windows").contains("Windows OCR"));
    assert!(missing_backend_hint_for_os("macos").contains("Vision"));
    if ocr_backend_available() {
        assert!(ocr_backend_diagnostic().is_none());
    } else {
        assert!(ocr_backend_diagnostic().is_some_and(|msg| !msg.is_empty()));
    }

    // 3. Poison-tolerant bounded OCR cache eviction & recovery.
    let dir = tempfile::tempdir().expect("tempdir");
    let img = dir.path().join("one.png");
    std::fs::write(&img, MINIMAL_1X1_PNG).expect("write img");
    let meta = std::fs::metadata(&img).expect("meta");
    let key_for = |n: u64| OcrCacheKey {
        file_len: n,
        ..OcrCacheKey::from_metadata(img.clone(), &meta)
    };

    let mut cache = OcrResultCache::new(2, 1024);
    cache.insert(key_for(1), "alpha".to_string());
    cache.insert(key_for(2), "beta".to_string());
    assert_eq!(cache.get(&key_for(1)).as_deref(), Some("alpha"));
    cache.insert(key_for(3), "gamma".to_string());
    assert_eq!(cache.len(), 2);
    assert!(cache.get(&key_for(2)).is_none(), "key 2 must evict as LRU");
    assert_eq!(cache.get(&key_for(1)).as_deref(), Some("alpha"));
    assert_eq!(cache.get(&key_for(3)).as_deref(), Some("gamma"));
    assert!(cache.total_bytes() <= 1024);

    let shared = Arc::new(Mutex::new(OcrResultCache::new(2, 1024)));
    let shared_clone = Arc::clone(&shared);
    let _ = std::thread::spawn(move || {
        let _g = shared_clone.lock().unwrap();
        panic!("poison mutex");
    })
    .join();
    let mut recovered = shared.lock().unwrap_or_else(|e| e.into_inner());
    recovered.insert(key_for(9), "recovered".to_string());
    assert_eq!(recovered.get(&key_for(9)).as_deref(), Some("recovered"));
}
