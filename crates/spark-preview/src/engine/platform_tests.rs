//! Cross-platform unit tests for Linux Freedesktop thumbnail caching and Windows DIB helpers.

use super::linux::{
    file_uri_from_bytes, freedesktop_file_uri, freedesktop_thumbnail_filename,
    lookup_freedesktop_thumbnail_in, md5_hex,
};
use super::png_dimensions;
use super::tests_support::{push_chunk, sample_png};
use super::windows::{bgra_bitmap_to_rgba_png, encode_wide_nul, win32_parsing_path};

#[test]
fn md5_matches_rfc1321_vectors_and_freedesktop_uri_hashes() {
    assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        md5_hex(b"message digest"),
        "f96b697d7cb7938d525a2f31aaf161d0"
    );
    assert_eq!(
        md5_hex(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"),
        "d174ab98d277d9f5a5611c2c9f419d9f"
    );
    // 64-byte boundary padding checks (56-byte exact boundary + RFC 1321 80-byte vector).
    let fifty_six = [b'x'; 56];
    assert_eq!(md5_hex(&fifty_six), "668a72d5ba17f08e62dabcafad6db14b");
    assert_eq!(
        md5_hex(
            b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
        ),
        "57edf4a22be3c955ac49da2e2107b67a"
    );

    let uri = file_uri_from_bytes("/var/tmp/my folder/报告 #1?[v2].pdf".as_bytes());
    assert_eq!(
        uri,
        "file:///var/tmp/my%20folder/%E6%8A%A5%E5%91%8A%20%231%3F%5Bv2%5D.pdf"
    );
    assert_eq!(
        file_uri_from_bytes(b"/tmp/test image.png"),
        "file:///tmp/test%20image.png"
    );
    assert_eq!(md5_hex(b"file:///tmp/test%20image.png").len(), 32);
}

#[test]
fn freedesktop_cache_lookup_prefers_large_falls_back_to_normal_and_checks_mtime() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("space & hash #1.svg");
    std::fs::write(&source, b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();

    let canonical_uri = freedesktop_file_uri(&source);
    assert!(canonical_uri.starts_with("file:///"));
    assert!(canonical_uri.contains("space%20&%20hash%20%231.svg"));

    let thumb_root = temp.path().join("xdg-cache").join("thumbnails");
    let large_dir = thumb_root.join("large");
    let normal_dir = thumb_root.join("normal");
    std::fs::create_dir_all(&large_dir).unwrap();
    std::fs::create_dir_all(&normal_dir).unwrap();

    let thumb_name = freedesktop_thumbnail_filename(&source);
    assert_eq!(
        thumb_name,
        format!("{}.png", md5_hex(canonical_uri.as_bytes()))
    );

    let roots = vec![thumb_root];
    assert!(lookup_freedesktop_thumbnail_in(&roots, &source).is_none());

    // Corrupt non-PNG bytes in `normal` are ignored cleanly.
    std::fs::write(normal_dir.join(&thumb_name), b"not-a-png").unwrap();
    assert!(lookup_freedesktop_thumbnail_in(&roots, &source).is_none());

    // Valid PNG in `normal` hits as fallback when `large` is absent.
    let normal_png = sample_png(128, 96);
    std::fs::write(normal_dir.join(&thumb_name), &normal_png).unwrap();
    let hit_normal = lookup_freedesktop_thumbnail_in(&roots, &source).unwrap();
    assert_eq!(png_dimensions(&hit_normal), Some((128, 96)));

    // Valid PNG in `large` takes priority over `normal`.
    let large_png = sample_png(256, 192);
    std::fs::write(large_dir.join(&thumb_name), &large_png).unwrap();
    let hit_large = lookup_freedesktop_thumbnail_in(&roots, &source).unwrap();
    assert_eq!(png_dimensions(&hit_large), Some((256, 192)));

    // Stale `Thumb::MTime` metadata in `large` skips `large` and falls back to `normal`.
    let mut stale_large = b"\x89PNG\r\n\x1a\n".to_vec();
    stale_large.extend_from_slice(&large_png[8..33]);
    push_chunk(&mut stale_large, b"tEXt", b"Thumb::MTime\x001");
    stale_large.extend_from_slice(&large_png[33..]);
    std::fs::write(large_dir.join(&thumb_name), &stale_large).unwrap();

    let fallback = lookup_freedesktop_thumbnail_in(&roots, &source).unwrap();
    assert_eq!(png_dimensions(&fallback), Some((128, 96)));
}

#[test]
fn windows_path_normalization_utf16_and_bgra_bitmap_conversion_work_on_all_oses() {
    assert_eq!(
        win32_parsing_path(r"\\?\C:\Work\Spark\diagram.pdf"),
        r"C:\Work\Spark\diagram.pdf"
    );
    assert_eq!(
        win32_parsing_path(r"\\?\UNC\fileserver\share\deck.pptx"),
        r"\\fileserver\share\deck.pptx"
    );
    assert_eq!(win32_parsing_path("D:/Docs/预览.svg"), r"D:\Docs\预览.svg");
    assert!(encode_wide_nul("").is_none());
    assert!(encode_wide_nul("bad\0path").is_none());
    let wide = encode_wide_nul(r"C:\Temp\a.pdf").unwrap();
    assert_eq!(*wide.last().unwrap(), 0);
    assert_eq!(wide.len(), "C:\\Temp\\a.pdf".len() + 1);

    // Legacy GDI BGR0 (all alpha bytes zero) becomes opaque RGBA.
    let bgr0 = vec![0x10, 0x20, 0x30, 0x00, 0x40, 0x50, 0x60, 0x00];
    let png = bgra_bitmap_to_rgba_png(2, 1, &bgr0).expect("bgr0 png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let decoded = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!(decoded.get_pixel(0, 0).0, [0x30, 0x20, 0x10, 0xff]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0x60, 0x50, 0x40, 0xff]);

    // Alpha-aware ARGB preserves per-pixel transparency.
    let bgra = vec![0x00, 0x80, 0xff, 0x80, 0x00, 0x00, 0x00, 0x00];
    let alpha_png = bgra_bitmap_to_rgba_png(2, 1, &bgra).expect("bgra png");
    let decoded_alpha = image::load_from_memory(&alpha_png).unwrap().into_rgba8();
    assert_eq!(decoded_alpha.get_pixel(0, 0).0, [0xff, 0x80, 0x00, 0x80]);
    assert_eq!(decoded_alpha.get_pixel(1, 0).0, [0x00, 0x00, 0x00, 0x00]);

    assert!(bgra_bitmap_to_rgba_png(0, 10, &[]).is_none());
    assert!(bgra_bitmap_to_rgba_png(5000, 1, &vec![0; 5000 * 4]).is_none());
    assert!(bgra_bitmap_to_rgba_png(2, 2, &[0; 12]).is_none());
}

#[test]
fn linux_cli_thumbnailers_insert_double_dash_before_positional_paths() {
    use super::linux::{
        gdk_pixbuf_thumbnailer_args, pdftoppm_scaled_args, rsvg_convert_preview_args,
    };

    let pdf_args = pdftoppm_scaled_args("1", "1024", "-evil.pdf", "/tmp/out");
    assert_eq!(
        &pdf_args[pdf_args.len() - 3..],
        ["--", "-evil.pdf", "/tmp/out"]
    );

    let svg_args = rsvg_convert_preview_args("1024", "/tmp/out.png", "--evil.svg");
    assert_eq!(&svg_args[svg_args.len() - 2..], ["--", "--evil.svg"]);

    let pixbuf_args = gdk_pixbuf_thumbnailer_args("1024", "--evil.png", "/tmp/out.png");
    assert_eq!(
        pixbuf_args,
        ["-s", "1024", "--", "--evil.png", "/tmp/out.png"]
    );
}

#[test]
fn windows_shell_thumbnail_limiter_caps_concurrent_slots_and_releases_on_drop() {
    use super::windows::{MAX_SHELL_THUMBNAIL_THREADS, ShellThumbnailLimiter};
    use std::time::Duration;

    assert_eq!(MAX_SHELL_THUMBNAIL_THREADS, 4);
    let limiter = ShellThumbnailLimiter::new(MAX_SHELL_THUMBNAIL_THREADS);
    let mut held = Vec::new();
    for _ in 0..MAX_SHELL_THUMBNAIL_THREADS {
        held.push(
            limiter
                .acquire(Duration::from_millis(50))
                .expect("slot available"),
        );
    }
    assert!(
        limiter.acquire(Duration::from_millis(20)).is_none(),
        "5th concurrent slot must time out while 4 threads are busy"
    );
    held.pop();
    assert!(
        limiter.acquire(Duration::from_millis(50)).is_some(),
        "slot must become available once a worker finishes"
    );
}
