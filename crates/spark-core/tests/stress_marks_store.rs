//! Multi-threaded rapid save, load, corrupt-recovery, and atomic-write race stress for `MarkStore`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Instant;

use spark_core::{MarkEntry, MarkKind, MarkStore};

#[derive(Clone, Copy)]
struct MarksScale {
    label: &'static str,
    threads: usize,
    ops_per_thread: usize,
}

impl MarksScale {
    fn from_env() -> Self {
        let raw = std::env::var("SPARK_STRESS_SCALE").unwrap_or_default();
        let full = match raw.trim().to_ascii_lowercase().as_str() {
            "full" | "high" | "1" => true,
            "ci" | "fast" | "0" => false,
            _ => !cfg!(debug_assertions),
        };
        if full {
            Self {
                label: "full",
                threads: 12,
                ops_per_thread: 220,
            }
        } else {
            Self {
                label: "ci",
                threads: 6,
                ops_per_thread: 60,
            }
        }
    }
}

#[test]
#[ignore = "stress test — run on CI via -- --ignored"]
fn concurrent_mark_store_save_load_corrupt_recovery_and_race_probe() {
    let scale = MarksScale::from_env();
    let temp = tempfile::tempdir().expect("isolated tempdir");
    let coordinated_dir = temp.path().join("marks_coordinated");
    std::fs::create_dir_all(&coordinated_dir).expect("create marks_coordinated");

    let mut bad_store = MarkStore::new();
    let slot_err = bad_store
        .set(MarkEntry {
            slot: '9',
            label: "Bad".to_owned(),
            kind: MarkKind::Dir,
            target: "/opt/spark-bench/bad".to_owned(),
            icon_key: "folder".to_owned(),
            pinned_at_ms: 0,
        })
        .expect_err("digit slot must fail");
    assert!(slot_err.to_string().contains("ASCII letter a-z"));
    let target_err = bad_store
        .set(MarkEntry {
            slot: 'a',
            label: "Blank".to_owned(),
            kind: MarkKind::Dir,
            target: "   ".to_owned(),
            icon_key: "folder".to_owned(),
            pinned_at_ms: 0,
        })
        .expect_err("blank target must fail");
    assert!(target_err.to_string().contains("cannot be empty"));

    let write_lock = Arc::new(Mutex::new(()));
    let barrier = Arc::new(Barrier::new(scale.threads));
    let corrupt_injections = AtomicUsize::new(0);
    let valid_reads = AtomicUsize::new(0);
    let start = Instant::now();

    std::thread::scope(|scope| {
        for worker in 0..scale.threads {
            let dir = coordinated_dir.clone();
            let lock = Arc::clone(&write_lock);
            let barrier = Arc::clone(&barrier);
            let corrupt_ref = &corrupt_injections;
            let reads_ref = &valid_reads;
            scope.spawn(move || {
                barrier.wait();
                for step in 0..scale.ops_per_thread {
                    if worker.is_multiple_of(3) {
                        if step.is_multiple_of(7) {
                            let payloads: &[&[u8]] = &[
                                b"{corrupt-json",
                                b"   \n\t ",
                                br#"[{"slot":"9","label":"bad","kind":"dir","target":"/tmp"}]"#,
                            ];
                            {
                                let _guard = lock.lock().expect("writer mutex poisoned");
                                std::fs::write(
                                    MarkStore::file_path(&dir),
                                    payloads[step % payloads.len()],
                                )
                                .expect("inject corrupt marks.json");
                            }
                            corrupt_ref.fetch_add(1, Ordering::Relaxed);
                        } else {
                            let mut store = MarkStore::new();
                            for offset in 0..10u8 {
                                let ch = char::from(b'A' + ((step as u8 + offset) % 26));
                                store
                                    .set(MarkEntry {
                                        slot: ch,
                                        label: format!("  Slot {ch}  "),
                                        kind: MarkKind::Dir,
                                        target: format!("  /opt/spark-bench/slot_{ch}_{step}  "),
                                        icon_key: "folder".to_owned(),
                                        pinned_at_ms: step as u64,
                                    })
                                    .expect("set valid mark");
                            }
                            let _guard = lock.lock().expect("writer mutex poisoned");
                            store.save(&dir).expect("coordinated MarkStore::save");
                        }
                    } else {
                        let loaded = MarkStore::load(&dir);
                        assert!(loaded.len() <= 26);
                        let list = loaded.list();
                        for pair in list.windows(2) {
                            assert!(pair[0].slot < pair[1].slot, "marks must stay sorted");
                        }
                        for entry in &list {
                            assert!(entry.slot.is_ascii_lowercase());
                            assert!(!entry.target.is_empty());
                            assert_eq!(entry.target, entry.target.trim());
                            assert_eq!(loaded.find_slot(&entry.target), Some(entry.slot));
                        }
                        assert!(loaded.stacked_chips(4).len() <= 4);
                        if !list.is_empty() {
                            reads_ref.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });

    assert!(corrupt_injections.load(Ordering::Relaxed) > 0);
    let mut final_store = MarkStore::new();
    for b in b'a'..=b'z' {
        let slot = char::from(b);
        final_store
            .set(MarkEntry {
                slot,
                label: format!("Final {slot}"),
                kind: MarkKind::Url,
                target: format!("https://draki.dev/mark/{slot}"),
                icon_key: "globe".to_owned(),
                pinned_at_ms: 99,
            })
            .expect("set final mark");
    }
    final_store
        .save(&coordinated_dir)
        .expect("final clean save");
    let recovered = MarkStore::load(&coordinated_dir);
    assert_eq!(recovered.len(), 26, "MarkStore must recover all 26 slots");

    let race_dir = temp.path().join("marks_unsync_race");
    std::fs::create_dir_all(&race_dir).expect("create race_dir");
    let race_threads = 8usize;
    let race_barrier = Arc::new(Barrier::new(race_threads));
    let rename_errors = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for worker in 0..race_threads {
            let dir = race_dir.clone();
            let barrier = Arc::clone(&race_barrier);
            let errs = &rename_errors;
            scope.spawn(move || {
                let mut store = MarkStore::new();
                let slot = char::from(b'a' + u8::try_from(worker % 26).expect("slot"));
                store
                    .set(MarkEntry {
                        slot,
                        label: format!("Race {worker}"),
                        kind: MarkKind::File,
                        target: format!("/opt/spark-bench/race_{worker}"),
                        icon_key: "file".to_owned(),
                        pinned_at_ms: 1,
                    })
                    .expect("set race mark");
                barrier.wait();
                for _ in 0..40 {
                    if store.save(&dir).is_err() {
                        errs.fetch_add(1, Ordering::Relaxed);
                    }
                    let race_loaded = MarkStore::load(&dir);
                    assert!(race_loaded.len() <= 1);
                    for entry in race_loaded.list() {
                        assert!(entry.slot.is_ascii_lowercase());
                        assert!(entry.target.starts_with("/opt/spark-bench/race_"));
                    }
                }
            });
        }
    });
    final_store.save(&race_dir).expect("recover race_dir");
    assert!(!race_dir.join("marks.json.tmp").exists());
    assert_eq!(MarkStore::load(&race_dir).len(), 26);

    eprintln!(
        "[STRESS][spark-core::marks] scale={} threads={} ops={} elapsed_ms={:.2} \
         corrupt_injections={} valid_reads={} unsync_tmp_race_errs={}",
        scale.label,
        scale.threads,
        scale.threads * scale.ops_per_thread,
        start.elapsed().as_secs_f64() * 1_000.0,
        corrupt_injections.load(Ordering::Relaxed),
        valid_reads.load(Ordering::Relaxed),
        rename_errors.load(Ordering::Relaxed),
    );
}
