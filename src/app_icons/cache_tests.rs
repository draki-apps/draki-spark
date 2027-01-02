use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::cache::{IconCache, MAX_NEGATIVE_CACHE_ENTRIES, MAX_POSITIVE_CACHE_ENTRIES};
use super::freedesktop::{IconSearchDirs, resolve_freedesktop_icon};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use super::is_png_file;
use super::{cached_app_icon, icon_cache};

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae,
    0x42, 0x60, 0x82,
];

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard {
    dir: PathBuf,
    tracked_files: Vec<PathBuf>,
}

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "draki-spark-icon-cache-{tag}-{}-{seq}",
            std::process::id(),
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp icon cache dir");
        Self {
            dir,
            tracked_files: Vec::new(),
        }
    }

    fn path(&self) -> &Path {
        &self.dir
    }

    #[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
    fn track_file(&mut self, path: impl Into<PathBuf>) {
        self.tracked_files.push(path.into());
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        for file in &self.tracked_files {
            let _ = std::fs::remove_file(file);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn positive_and_negative_cache_entries_stay_strictly_bounded() {
    let base = Instant::now();
    let ttl = Duration::from_secs(15);
    let mut cache = IconCache::with_limits(MAX_POSITIVE_CACHE_ENTRIES, 4, ttl);

    for idx in 0..(MAX_POSITIVE_CACHE_ENTRIES + 40) {
        let key = format!("/Applications/App{idx}.app");
        let val = format!("/tmp/cache/icon-{idx}.png");
        assert_eq!(cache.insert_hit(key, val.clone()), val);
    }
    assert_eq!(cache.counts().0, MAX_POSITIVE_CACHE_ENTRIES);
    // Oldest 40 entries were evicted FIFO; newest 1,024 entries remain warm.
    assert!(cache.get("/Applications/App0.app", base).is_none());
    assert!(cache.get("/Applications/App39.app", base).is_none());
    assert_eq!(
        cache.get("/Applications/App40.app", base),
        Some("/tmp/cache/icon-40.png")
    );
    assert_eq!(
        cache.get(
            &format!("/Applications/App{}.app", MAX_POSITIVE_CACHE_ENTRIES + 39),
            base,
        ),
        Some(format!("/tmp/cache/icon-{}.png", MAX_POSITIVE_CACHE_ENTRIES + 39).as_str())
    );

    // Negative capacity is bounded independently without evicting positive hits.
    for idx in 0..6 {
        cache.insert_miss(format!("/Applications/Missing{idx}.app"), base);
    }
    assert_eq!(cache.counts(), (MAX_POSITIVE_CACHE_ENTRIES, 4));
    assert!(cache.get("/Applications/Missing0.app", base).is_none());
    assert!(cache.get("/Applications/Missing1.app", base).is_none());
    assert_eq!(
        cache.get("/Applications/Missing2.app", base + Duration::from_secs(5)),
        Some("")
    );

    // Refreshing one live miss extends its TTL without double-counting; sweep purges expired first.
    let t_refresh = base + Duration::from_secs(10);
    cache.insert_miss("/Applications/Missing2.app".to_owned(), t_refresh);
    assert_eq!(cache.counts().1, 4);
    let t_after_first_ttl = base + ttl + Duration::from_secs(1);
    cache.insert_miss("/Applications/AfterSweep.app".to_owned(), t_after_first_ttl);
    assert_eq!(cache.counts().1, 2);
    assert_eq!(
        cache.get("/Applications/Missing2.app", t_after_first_ttl),
        Some("")
    );

    // Empty hit paths, zero-capacity caches, and default `IconCache::new()` cap behave cleanly.
    let mut disabled = IconCache::with_limits(0, 0, ttl);
    assert_eq!(
        disabled.insert_hit("k".into(), "/tmp/a.png".into()),
        "/tmp/a.png"
    );
    disabled.insert_miss("m".into(), base);
    assert_eq!(disabled.counts(), (0, 0));

    let mut default_cache = IconCache::new();
    assert!(
        default_cache
            .insert_hit("empty".into(), String::new())
            .is_empty()
    );
    for idx in 0..(MAX_NEGATIVE_CACHE_ENTRIES + 4) {
        default_cache.insert_miss(format!("neg-{idx}"), base);
    }
    assert_eq!(default_cache.counts(), (0, MAX_NEGATIVE_CACHE_ENTRIES));
}

#[test]
fn negative_cache_blocks_repeated_misses_until_ttl_then_upgrades_to_hit() {
    let t0 = Instant::now();
    let ttl = Duration::from_secs(15);
    let mut cache = IconCache::with_limits(8, 8, ttl);

    cache.insert_miss("/Applications/Pending.app".to_owned(), t0);
    assert_eq!(
        cache.get("/Applications/Pending.app", t0 + Duration::from_secs(14)),
        Some("")
    );
    assert!(
        cache
            .get("/Applications/Pending.app", t0 + Duration::from_secs(15))
            .is_none()
    );

    let settled = cache.insert_hit(
        "/Applications/Pending.app".to_owned(),
        "/tmp/cache/pending.png".to_owned(),
    );
    assert_eq!(settled, "/tmp/cache/pending.png");
    assert_eq!(cache.counts(), (1, 0));

    // A racing negative insert or duplicate render must never clobber an established positive hit.
    cache.insert_miss(
        "/Applications/Pending.app".to_owned(),
        t0 + Duration::from_secs(20),
    );
    assert_eq!(
        cache.insert_hit(
            "/Applications/Pending.app".to_owned(),
            "/tmp/cache/other.png".to_owned(),
        ),
        "/tmp/cache/pending.png"
    );
    assert_eq!(
        cache.get("/Applications/Pending.app", t0 + Duration::from_secs(60)),
        Some("/tmp/cache/pending.png")
    );
}

#[test]
fn warm_global_cache_hit_serves_trimmed_path_with_zero_disk_reprobe() {
    let sandbox = TempDirGuard::new("zero-reprobe");
    let phantom_target = sandbox.path().join("PhantomWarmHit.app");
    let key = phantom_target.to_string_lossy().into_owned();
    let expected_png = sandbox.path().join("cached-phantom.png");
    let expected_str = expected_png.to_string_lossy().into_owned();

    {
        let mut cache = icon_cache()
            .write()
            .expect("app icon cache rwlock poisoned");
        cache.insert_hit(key.clone(), expected_str.clone());
    }
    assert!(!phantom_target.exists());
    assert_eq!(cached_app_icon(&key), expected_str);
    assert_eq!(cached_app_icon(&format!("  {key}\n")), expected_str);

    let missing = sandbox
        .path()
        .join("DefinitelyMissingApp.app")
        .to_string_lossy()
        .into_owned();
    assert!(cached_app_icon(&missing).is_empty());
    {
        let cache = icon_cache().read().expect("app icon cache rwlock poisoned");
        assert_eq!(cache.get(&missing, Instant::now()), Some(""));
    }
    assert!(cached_app_icon(&missing).is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_warm_cache_hit_survives_bundle_removal_without_stat() {
    let mut sandbox = TempDirGuard::new("macos-deleted-source");
    let bundle_dir = sandbox.path().join("Ephemeral.app");
    let resources = bundle_dir.join("Contents/Resources");
    std::fs::create_dir_all(&resources).expect("create bundle resources");
    std::fs::write(
        bundle_dir.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?><plist><dict>
<key>CFBundleIconFile</key><string>AppIcon</string></dict></plist>"#,
    )
    .expect("write plist");
    std::fs::write(resources.join("AppIcon.png"), TINY_PNG).expect("write icon");

    let bundle_str = bundle_dir.to_string_lossy().into_owned();
    let cached = cached_app_icon(&bundle_str);
    sandbox.track_file(&cached);
    assert!(is_png_file(Path::new(&cached)));

    // Remove the `.app` bundle completely; warm lookup must not `stat()` the bundle path.
    std::fs::remove_dir_all(&bundle_dir).expect("remove source bundle");
    assert!(!bundle_dir.exists());
    assert_eq!(cached_app_icon(&bundle_str), cached);
    assert_eq!(cached_app_icon(&format!(" {bundle_str} ")), cached);
}

#[cfg(target_os = "linux")]
#[test]
fn linux_warm_cache_hit_survives_source_removal_without_stat() {
    let mut sandbox = TempDirGuard::new("linux-deleted-source");
    let direct_png = sandbox.path().join("ephemeral-icon.png");
    std::fs::write(&direct_png, TINY_PNG).expect("write direct png");

    let raw = direct_png.to_string_lossy().into_owned();
    let cached = cached_app_icon(&raw);
    sandbox.track_file(&cached);
    assert!(is_png_file(Path::new(&cached)));

    std::fs::remove_file(&direct_png).expect("remove direct png");
    assert!(!direct_png.exists());
    assert_eq!(cached_app_icon(&raw), cached);
}

#[test]
fn freedesktop_icon_stem_handles_multibyte_utf8_without_panicking() {
    let sandbox = TempDirGuard::new("utf8-freedesktop");
    let apps_dir = sandbox.path().join("Adwaita/64x64/apps");
    std::fs::create_dir_all(&apps_dir).expect("create theme apps dir");
    let cjk_png = apps_dir.join("应用.png");
    let emoji_png = apps_dir.join("🚀图标.png");
    std::fs::write(&cjk_png, TINY_PNG).expect("write cjk png");
    std::fs::write(&emoji_png, TINY_PNG).expect("write emoji png");

    let dirs = IconSearchDirs {
        theme_roots: vec![sandbox.path().to_path_buf()],
        pixmap_roots: Vec::new(),
    };
    assert_eq!(
        resolve_freedesktop_icon("应用.PNG", "Adwaita", &dirs),
        Some(cjk_png)
    );
    assert_eq!(
        resolve_freedesktop_icon("🚀图标.xpm", "Adwaita", &dirs),
        Some(emoji_png)
    );
    // Mid-codepoint `len - 4` splits across 2-byte ("éabc"), 3-byte ("微信"), and 4-byte ("🚀a") UTF-8:
    for missing_unicode in ["éabc", "微信", "🚀a", "é"] {
        assert!(resolve_freedesktop_icon(missing_unicode, "Adwaita", &dirs).is_none());
    }
}

#[test]
fn png_header_validation_rejects_corrupt_zero_and_oversized_dimensions() {
    use super::MAX_PNG_DIMENSION;
    use super::png::parse_png_dimensions;

    assert_eq!(parse_png_dimensions(TINY_PNG), Some((1, 1)));
    assert_eq!(parse_png_dimensions(b"not a png header at all"), None);
    assert_eq!(parse_png_dimensions(&TINY_PNG[..16]), None);

    let mut zero = TINY_PNG[..24].to_vec();
    zero[16..20].copy_from_slice(&0_u32.to_be_bytes());
    assert_eq!(parse_png_dimensions(&zero), None);

    let mut giant = TINY_PNG[..24].to_vec();
    giant[16..20].copy_from_slice(&(MAX_PNG_DIMENSION + 1).to_be_bytes());
    assert_eq!(parse_png_dimensions(&giant), None);

    assert!(super::png::encode_rgba_png(MAX_PNG_DIMENSION + 1, 1, &[]).is_none());
}

#[test]
fn atomic_write_and_png_check_reject_corrupt_oversized_and_symlink_paths() {
    use super::{MAX_CACHED_PNG_BYTES, atomic_copy_file, atomic_write_bytes, is_png_file};

    let sandbox = TempDirGuard::new("hardening-bounds");
    let valid = sandbox.path().join("valid.png");
    assert!(atomic_write_bytes(&valid, "t", TINY_PNG));
    assert!(is_png_file(&valid));

    let corrupt = sandbox.path().join("corrupt.png");
    std::fs::write(&corrupt, b"corrupt-data-not-png-header").expect("write corrupt");
    assert!(!is_png_file(&corrupt));

    let oversized = sandbox.path().join("giant.png");
    let file = std::fs::File::create(&oversized).expect("create oversized");
    file.set_len(MAX_CACHED_PNG_BYTES + 1)
        .expect("grow oversized");
    assert!(!is_png_file(&oversized));
    assert!(!atomic_copy_file(
        &oversized,
        &sandbox.path().join("out.png"),
        "cp"
    ));

    #[cfg(unix)]
    {
        let link = sandbox.path().join("link.png");
        std::os::unix::fs::symlink(&valid, &link).expect("create symlink");
        assert!(!is_png_file(&link));
        assert!(!atomic_write_bytes(&link, "t", TINY_PNG));
    }
}

#[test]
fn icon_cache_read_write_helpers_recover_from_poisoned_rwlock() {
    let lock = std::sync::RwLock::new(IconCache::new());
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut guard = lock.write().expect("acquire lock");
        guard.insert_hit("k".into(), "v".into());
        panic!("intentional poison");
    }));
    assert!(lock.is_poisoned());
    let recovered = lock.read().unwrap_or_else(|e| e.into_inner());
    assert_eq!(recovered.get("k", Instant::now()), Some("v"));
}
