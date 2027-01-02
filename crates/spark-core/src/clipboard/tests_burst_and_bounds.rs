use std::sync::Arc;

use super::hash::{content_hash, sha256_hex};
use super::{ClipboardStore, MAX_IMAGE_CLIP_BYTES, MAX_TEXT_CLIP_BYTES, MAX_UNPINNED_TEXT_BYTES};

fn item_id_num(id: &str) -> i64 {
    id.strip_prefix("clipboard:")
        .and_then(|raw| raw.parse().ok())
        .expect("clipboard:<id>")
}

#[test]
fn consecutive_text_and_image_bursts_coalesce_without_losing_updates_or_deletes()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let store = ClipboardStore::open(&dir.path().join("clips.sqlite"))?;

    for _ in 0..500 {
        assert!(store.record("burst-payload", Some("Terminal"))?);
    }
    assert_eq!(store.count()?, 1);
    let first_row = &store.search("", 5)?[0];
    let ts_initial = first_row.score;
    assert_eq!(first_row.subtitle, "Terminal");

    // Same head with `None` source_app also coalesces without churning SQLite timestamps.
    for _ in 0..100 {
        assert!(store.record("burst-payload", None)?);
    }
    assert_eq!(store.search("", 5)?[0].score, ts_initial);

    // Changing `source_app` on the duplicate refreshes `source_app` and `created_at`.
    assert!(store.record("burst-payload", Some("Editor"))?);
    let updated_row = &store.search("", 5)?[0];
    assert_eq!(updated_row.subtitle, "Editor");
    assert!(updated_row.score > ts_initial);

    // Deleting the head invalidates the head cache so an immediate re-copy inserts cleanly.
    store.delete(item_id_num(&updated_row.id))?;
    assert_eq!(store.count()?, 0);
    assert!(store.record("burst-payload", Some("Editor"))?);
    assert_eq!(store.count()?, 1);

    // Image consecutive burst: `record_new_image` returns `Some` once, then `None` 99 times.
    let img = b"fake-png-burst-frame-001";
    let (img_id, img_path) = store
        .record_new_image(img, 320, 200, Some("Preview"))?
        .expect("first image inserted");
    for _ in 0..99 {
        assert!(
            store
                .record_new_image(img, 320, 200, Some("Preview"))?
                .is_none()
        );
        assert_eq!(store.record_image(img, 320, 200, None, None)?, Some(img_id));
    }
    assert!(img_path.is_file());
    assert_eq!(store.count()?, 2);
    Ok(())
}

#[test]
fn payload_caps_and_byte_budget_evict_unpinned_while_preserving_pinned_items() -> anyhow::Result<()>
{
    let store = ClipboardStore::open_in_memory()?;

    // Single payloads exceeding per-clip caps are ignored before hashing/storing.
    let too_big_text = "x".repeat(MAX_TEXT_CLIP_BYTES + 1);
    assert!(!store.record(&too_big_text, Some("Notes"))?);
    let too_big_img = vec![7_u8; MAX_IMAGE_CLIP_BYTES + 1];
    assert!(
        store
            .record_image(&too_big_img, 10, 10, None, None)?
            .is_none()
    );
    assert_eq!(store.count()?, 0);

    // Max-allowed single-line 2 MiB clip records cleanly with an 80-char truncated preview.
    let exact_cap = format!("head-token {}", "a".repeat(MAX_TEXT_CLIP_BYTES - 11));
    assert_eq!(exact_cap.len(), MAX_TEXT_CLIP_BYTES);
    assert!(store.record(&exact_cap, Some("Notes"))?);
    let preview_hit = &store.search("head-token", 1)?[0];
    assert_eq!(preview_hit.title.chars().count(), 80);
    assert!(preview_hit.title.ends_with('…'));
    store.clear()?;

    // Pin one large text clip (1 MiB) and one image clip; neither may ever be evicted.
    let pinned_text = format!("pinned-anchor {}", "P".repeat(1024 * 1024));
    assert!(store.record(&pinned_text, Some("Notes"))?);
    let pinned_text_id = item_id_num(&store.search("pinned-anchor", 1)?[0].id);
    assert!(store.toggle_pin(pinned_text_id)?);

    let (pinned_img_id, pinned_img_path) = store
        .record_new_image(b"pinned-png-survivor", 64, 64, Some("Preview"))?
        .expect("pinned image");
    assert!(store.toggle_pin(pinned_img_id)?);

    // Burst 20 x 1 MiB unpinned text clips (20 MiB > 16 MiB MAX_UNPINNED_TEXT_BYTES).
    let chunk_size = 1024 * 1024;
    assert_eq!(MAX_UNPINNED_TEXT_BYTES / chunk_size, 16);
    for idx in 1..=20 {
        let header = format!("burst-mb-{idx:02} ");
        let body = format!("{header}{}", "z".repeat(chunk_size - header.len()));
        assert_eq!(body.len(), chunk_size);
        assert!(store.record(&body, Some("Logs"))?);
    }

    // Exactly 16 unpinned 1 MiB clips + 2 pinned items = 18 total rows!
    assert_eq!(store.count()?, 18);
    assert_eq!(store.search("pinned-anchor", 5)?.len(), 1);
    assert!(
        pinned_img_path.is_file(),
        "pinned PNG must survive byte eviction"
    );
    for evicted_idx in 1..=4 {
        assert!(
            store
                .search(&format!("burst-mb-{evicted_idx:02}"), 5)?
                .is_empty(),
            "expected burst-mb-{evicted_idx:02} to be evicted by byte cap"
        );
    }
    for kept_idx in 5..=20 {
        assert_eq!(
            store.search(&format!("burst-mb-{kept_idx:02}"), 5)?.len(),
            1,
            "expected burst-mb-{kept_idx:02} to remain in ring"
        );
    }
    Ok(())
}

#[test]
fn privacy_filters_bundle_ids_paths_and_rejects_traversal_symlinks_and_poison() -> anyhow::Result<()>
{
    assert_eq!(
        content_hash("hello"),
        "a430d84680aabd0bc4f01f04cb72767a00000005"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
    for len in [55_usize, 56, 57, 63, 64, 65, 128, 129] {
        let sample = vec![b'a'; len];
        assert_eq!(sha256_hex(&sample).len(), 64);
    }

    let excluded_sources = [
        "/Applications/1Password.app",
        r"C:\Program Files\1Password\app\8\1Password.exe",
        r"C:\Program Files\Bitwarden\Bitwarden.exe",
        "com.1password.1password",
        "2BUA8C4S2C.com.1password.browser-helper",
        "com.agilebits.onepassword7",
        "com.bitwarden.desktop",
        "org.keepassxc.KeePassXC",
        "org.keepassxc.KeePassXC.desktop",
        "keepassxc_proxy",
        "com.apple.keychainaccess",
        "com.apple.Passwords",
        "com.dashlane.Dashlane",
        "com.lastpass.LastPass",
    ];
    for source in excluded_sources {
        assert!(
            ClipboardStore::is_excluded_app(source),
            "expected `{source}` to be excluded"
        );
    }
    for allowed in [
        "PasswordResetGuide",
        "KeychainTutorial",
        "/Applications/Notes.app",
        r"C:\Program Files\Microsoft VS Code\Code.exe",
        "org.gnome.TextEditor.desktop",
    ] {
        assert!(
            !ClipboardStore::is_excluded_app(allowed),
            "expected `{allowed}` NOT to be excluded"
        );
    }

    // Path traversal via `<image_dir>/../outside.png` must be rejected by `execute_action`.
    let dir = tempfile::tempdir()?;
    let outside_png = dir.path().join("outside.png");
    std::fs::write(&outside_png, b"outside")?;
    let store = Arc::new(ClipboardStore::open(&dir.path().join("clips.sqlite"))?);
    std::fs::create_dir_all(&store.image_dir)?;
    let traversal = store
        .image_dir
        .join("..")
        .join("outside.png")
        .to_string_lossy()
        .into_owned();
    assert!(!store.is_managed_image_path(&traversal));
    assert!(
        store
            .execute_action(
                "clipboard:999",
                ClipboardStore::ACTION_COPY_IMAGE,
                &traversal
            )
            .is_err()
    );
    assert!(outside_png.is_file());

    #[cfg(unix)]
    {
        let payload = b"symlink-trap-png";
        let target_hash = sha256_hex(payload);
        let trap_path = store.image_dir.join(format!("{target_hash}.png"));
        std::os::unix::fs::symlink(&outside_png, &trap_path)?;
        assert!(
            store
                .record_image(payload, 8, 8, Some("Preview"), None)
                .is_err(),
            "must refuse writing through pre-planted symlink"
        );
        assert!(
            store
                .execute_action(
                    "clipboard:999",
                    ClipboardStore::ACTION_COPY_IMAGE,
                    &trap_path.to_string_lossy()
                )
                .is_err(),
            "must refuse copying symlinked PNG"
        );
        std::fs::remove_file(&trap_path)?;
    }

    // Poison both mutexes on a panicking worker thread and confirm zero-panic recovery.
    let poisoned_store = Arc::clone(&store);
    let _ = std::thread::spawn(move || {
        let _c = poisoned_store.lock();
        let _m = poisoned_store.lock_meta();
        panic!("simulated panic while holding clipboard locks");
    })
    .join();

    assert!(store.record("recovered after poison", Some("Notes"))?);
    assert_eq!(store.count()?, 1);
    assert_eq!(store.search("recovered", 5)?.len(), 1);
    Ok(())
}
