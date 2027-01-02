//! Multi-threaded concurrency, corruption eviction, and filesystem race stress for `BaselineCache`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, RwLock};
use std::time::Instant;

use draki_plugin_updater::{UpdaterError, compute_sha256_hex};

#[path = "../src/updater"]
mod updater {
    #[allow(dead_code)]
    pub mod baseline;
    #[allow(dead_code)]
    pub mod fs_util;
    pub mod package {
        #[allow(dead_code)]
        pub struct LaunchRequest {
            pub program: String,
            pub args: Vec<String>,
            pub make_executable: bool,
        }
        pub use super::fs_util::sanitize_artifact_filename;
        pub(in crate::updater) use super::fs_util::{install_io, unsafe_filename, write_atomic};
    }
}

use updater::baseline::BaselineCache;

struct IsolatedDir {
    path: PathBuf,
}

impl IsolatedDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "spark-stress-baseline-{tag}-{}-{nanos:x}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create isolated temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for IsolatedDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn synthetic_payload(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed ^ 0xA5A5_5A5A_F0F0_0F0F;
    let mut out = vec![0u8; len];
    for chunk in out.chunks_mut(8) {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let bytes = (z ^ (z >> 31)).to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    out
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn concurrent_baseline_cache_save_load_corruption_and_race_probe() {
    let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
    let full = match raw.trim().to_ascii_lowercase().as_str() {
        "full" | "high" | "1" => true,
        "ci" | "fast" | "0" => false,
        _ => !cfg!(debug_assertions),
    };
    let (label, threads, ops, payload_len) = if full {
        ("full", 10usize, 80usize, 128 * 1024usize)
    } else {
        ("ci", 6, 30, 32 * 1024)
    };

    let dir = IsolatedDir::new("cache");
    let cache = BaselineCache::new(dir.path().join("coordinated"));
    let platform = "macos-aarch64";

    type CachedPayload = (String, String, Vec<u8>, String);
    let payloads: Arc<Vec<CachedPayload>> = Arc::new(
        (0..6usize)
            .map(|idx| {
                let ver = format!("0.3.{idx}");
                let file = format!("spark-{ver}.app.tar.gz");
                let bytes = synthetic_payload(payload_len, idx as u64 + 11);
                let sha = compute_sha256_hex(&bytes);
                (ver, file, bytes, sha)
            })
            .collect(),
    );

    let (init_ver, init_file, init_bytes, _) = &payloads[0];
    cache
        .store(init_ver, platform, init_file, init_bytes)
        .expect("seed initial baseline");

    let rw_gate = Arc::new(RwLock::new(()));
    let barrier = Arc::new(Barrier::new(threads));
    let verified_hits = AtomicUsize::new(0);
    let evictions = AtomicUsize::new(0);
    let start = Instant::now();

    std::thread::scope(|scope| {
        for worker in 0..threads {
            let cache = cache.clone();
            let payloads = Arc::clone(&payloads);
            let gate = Arc::clone(&rw_gate);
            let barrier = Arc::clone(&barrier);
            let hits_ref = &verified_hits;
            let evict_ref = &evictions;
            scope.spawn(move || {
                barrier.wait();
                for step in 0..ops {
                    let (ver, file, bytes, sha) = &payloads[(worker + step) % payloads.len()];
                    if worker.is_multiple_of(3) {
                        let _guard = gate.write().expect("baseline rwlock poisoned");
                        match step % 8 {
                            3 => {
                                fs::create_dir_all(cache.dir()).expect("create baseline dir");
                                fs::write(cache.metadata_path(), b"{corrupt-metadata")
                                    .expect("write corrupt metadata");
                                assert!(cache.load_matching(ver, platform).is_none());
                                assert!(!cache.dir().exists());
                                evict_ref.fetch_add(1, Ordering::Relaxed);
                            }
                            6 => {
                                cache
                                    .store(ver, platform, file, bytes)
                                    .expect("store before tamper");
                                let mut tampered = bytes[..64.min(bytes.len())].to_vec();
                                tampered[0] ^= 0xFF;
                                fs::write(cache.dir().join(file), &tampered).expect("tamper");
                                assert!(cache.load_matching(ver, platform).is_none());
                                assert!(!cache.dir().exists());
                                evict_ref.fetch_add(1, Ordering::Relaxed);
                            }
                            _ => {
                                let meta = cache
                                    .store(ver, platform, file, bytes)
                                    .expect("coordinated BaselineCache::store");
                                assert_eq!(&meta.sha256, sha);
                            }
                        }
                    } else {
                        let _guard = gate.read().expect("baseline rwlock poisoned");
                        if let Some(meta) = cache.read_metadata()
                            && let Some((_, _, _, expected_sha)) =
                                payloads.iter().find(|(v, _, _, _)| *v == meta.version)
                            && let Some(loaded) = cache.load_matching(&meta.version, platform)
                        {
                            assert_eq!(compute_sha256_hex(&loaded), *expected_sha);
                            hits_ref.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });

    assert!(verified_hits.load(Ordering::Relaxed) > 0);
    assert!(evictions.load(Ordering::Relaxed) > 0);
    for unsafe_name in ["../escape.dmg", "baseline.json"] {
        match cache.store("0.4.0", platform, unsafe_name, b"bad") {
            Err(UpdaterError::InstallFailed(msg)) => {
                assert!(
                    msg.contains("unsafe update filename"),
                    "{unsafe_name}: {msg}"
                );
            }
            other => panic!("expected InstallFailed for {unsafe_name}, got {other:?}"),
        }
    }
    match cache.store("   ", platform, "spark-0.4.0.dmg", b"bad") {
        Err(UpdaterError::InstallFailed(msg)) => {
            assert!(
                msg.contains("version and platform must not be empty"),
                "{msg}"
            );
        }
        other => panic!("expected empty-version InstallFailed, got {other:?}"),
    }
    match cache.store("0.4.0", platform, "spark-0.4.0.dmg", b"") {
        Err(UpdaterError::InstallFailed(msg)) => {
            assert!(msg.contains("outside supported bounds"), "{msg}");
        }
        other => panic!("expected empty-payload InstallFailed, got {other:?}"),
    }

    let (last_ver, last_file, last_bytes, last_sha) = &payloads[0];
    cache
        .store(last_ver, platform, last_file, last_bytes)
        .expect("final clean baseline store");
    assert!(cache.load_matching("9.9.9", platform).is_none());
    assert!(cache.load_matching(last_ver, "linux-x86_64").is_none());
    let entries: Vec<String> = fs::read_dir(cache.dir())
        .expect("read baseline dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(
        entries.len(),
        2,
        "expected 1 archive + baseline.json: {entries:?}"
    );
    assert_eq!(
        cache.load_matching(last_ver, platform).as_deref(),
        Some(last_bytes.as_slice())
    );
    assert_eq!(cache.read_metadata().expect("metadata").sha256, *last_sha);

    let race_cache = BaselineCache::new(dir.path().join("unsync_race"));
    let race_threads = 8usize;
    let race_barrier = Arc::new(Barrier::new(race_threads));
    let race_store_errs = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for worker in 0..race_threads {
            let cache = race_cache.clone();
            let payloads = Arc::clone(&payloads);
            let barrier = Arc::clone(&race_barrier);
            let errs = &race_store_errs;
            scope.spawn(move || {
                barrier.wait();
                for step in 0..25 {
                    let (ver, file, bytes, sha) = &payloads[(worker + step) % payloads.len()];
                    if worker.is_multiple_of(2) {
                        if cache.store(ver, platform, file, bytes).is_err() {
                            errs.fetch_add(1, Ordering::Relaxed);
                        }
                    } else if let Some(loaded) = cache.load_matching(ver, platform) {
                        assert_eq!(compute_sha256_hex(&loaded), *sha);
                    }
                }
            });
        }
    });
    race_cache
        .store(last_ver, platform, last_file, last_bytes)
        .expect("recover race_cache");
    assert_eq!(
        race_cache.load_matching(last_ver, platform).as_deref(),
        Some(last_bytes.as_slice())
    );

    eprintln!(
        "[STRESS][updater::baseline_cache] scale={} threads={} ops={} elapsed_ms={:.2} \
         verified_hits={} evictions={} unsync_fs_race_errs={}",
        label,
        threads,
        threads * ops,
        start.elapsed().as_secs_f64() * 1_000.0,
        verified_hits.load(Ordering::Relaxed),
        evictions.load(Ordering::Relaxed),
        race_store_errs.load(Ordering::Relaxed),
    );
}
