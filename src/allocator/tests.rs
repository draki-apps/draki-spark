#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
mod desktop {
    use std::cell::Cell;
    use std::ffi::{c_long, c_ulonglong, c_void};
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::super::{DEFAULT_PURGE_DELAY_MS, DesktopAllocator, MI_OPTION_PURGE_DELAY};

    const CHILD_MODE_ENV: &str = "SPARK_ALLOCATOR_TEST_MODE";

    thread_local! {
        static IS_RUNTIME_WORKER: Cell<bool> = const { Cell::new(false) };
    }

    struct CollectCounters {
        main_non_force: AtomicUsize,
        worker_non_force: AtomicUsize,
        worker_force: AtomicUsize,
    }

    struct ResetDeferredFree;

    impl Drop for ResetDeferredFree {
        fn drop(&mut self) {
            // SAFETY: Clearing the deferred-free hook before `counters` drops.
            unsafe {
                libmimalloc_sys::mi_register_deferred_free(None, std::ptr::null_mut());
            }
        }
    }

    unsafe extern "C" fn record_collect(force: bool, _heartbeat: c_ulonglong, arg: *mut c_void) {
        // SAFETY: `arg` points to a heap-allocated `CollectCounters` that outlives
        // the registered hook and all runtime worker threads.
        let counters = unsafe { &*(arg as *const CollectCounters) };
        let on_worker = IS_RUNTIME_WORKER.try_with(Cell::get).unwrap_or(false);
        match (on_worker, force) {
            (true, false) => {
                counters.worker_non_force.fetch_add(1, Ordering::Release);
            }
            (true, true) => {
                counters.worker_force.fetch_add(1, Ordering::Release);
            }
            (false, false) => {
                counters.main_non_force.fetch_add(1, Ordering::Release);
            }
            (false, true) => {}
        }
    }

    fn run_isolated_child(test_name: &str, mode: &str, env_purge_delay: Option<&str>) {
        let exe = std::env::current_exe().expect("locate current test binary");
        let mut cmd = Command::new(exe);
        cmd.args(["--exact", test_name, "--test-threads=1"])
            .env(CHILD_MODE_ENV, mode)
            .env_remove("MIMALLOC_PURGE_DELAY")
            .env_remove("MIMALLOC_RESET_DELAY");
        if let Some(delay) = env_purge_delay {
            cmd.env("MIMALLOC_PURGE_DELAY", delay);
        }
        let output = cmd.output().expect("spawn isolated allocator test process");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "isolated allocator test ({mode}) failed:\nstdout:\n{stdout}\nstderr:\n{stderr}",
        );
        assert!(
            stdout.contains("1 passed"),
            "isolated allocator test ({mode}) did not match exact test `{test_name}`:\nstdout:\n{stdout}",
        );
    }

    #[test]
    fn configure_sets_default_and_respects_env_override_in_isolated_process() {
        match std::env::var(CHILD_MODE_ENV).as_deref() {
            Ok("default") => {
                let before = unsafe { libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) };
                assert_ne!(
                    before,
                    c_long::from(DEFAULT_PURGE_DELAY_MS),
                    "mimalloc default purge_delay must differ from our 100ms desktop override"
                );
                DesktopAllocator::configure();
                let after = unsafe { libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) };
                assert_eq!(after, c_long::from(DEFAULT_PURGE_DELAY_MS));
            }
            Ok("override") => {
                let before = unsafe { libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) };
                assert_eq!(before, 250);
                DesktopAllocator::configure();
                let after = unsafe { libmimalloc_sys::mi_option_get(MI_OPTION_PURGE_DELAY) };
                assert_eq!(after, 250);
            }
            _ => {
                let test_name = "allocator::tests::desktop::configure_sets_default_and_respects_env_override_in_isolated_process";
                run_isolated_child(test_name, "default", None);
                run_isolated_child(test_name, "override", Some("250"));
            }
        }
    }

    #[test]
    fn runtime_thread_park_hook_and_collect_idle_invoke_non_force_mi_collect() {
        if std::env::var(CHILD_MODE_ENV).as_deref() != Ok("park_hook") {
            let test_name = "allocator::tests::desktop::runtime_thread_park_hook_and_collect_idle_invoke_non_force_mi_collect";
            run_isolated_child(test_name, "park_hook", None);
            return;
        }

        let counters = Box::new(CollectCounters {
            main_non_force: AtomicUsize::new(0),
            worker_non_force: AtomicUsize::new(0),
            worker_force: AtomicUsize::new(0),
        });
        let _guard = ResetDeferredFree;
        unsafe {
            libmimalloc_sys::mi_register_deferred_free(
                Some(record_collect),
                (&*counters as *const CollectCounters).cast_mut().cast(),
            );
        }

        let _main_alloc = std::hint::black_box(vec![1u8; 64]);
        DesktopAllocator::collect_idle();
        assert!(
            counters.main_non_force.load(Ordering::Acquire) >= 1,
            "collect_idle() must trigger non-force mi_collect(false)"
        );

        let runtime = DesktopAllocator::build_runtime().expect("build app tokio runtime");
        runtime.block_on(async {
            tokio::spawn(async {
                IS_RUNTIME_WORKER.set(true);
                let _worker_alloc = std::hint::black_box(vec![0x5Au8; 64 * 1024]);
            })
            .await
            .expect("join worker task");
        });

        let deadline = Instant::now() + Duration::from_secs(2);
        while counters.worker_non_force.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert!(
            counters.worker_non_force.load(Ordering::Acquire) >= 1,
            "Tokio worker thread park hook must invoke collect_idle() (`mi_collect(false)`)"
        );
        assert_eq!(
            counters.worker_force.load(Ordering::Acquire),
            0,
            "park hook must call mi_collect(false), not forced collection"
        );
        drop(runtime);
    }

    #[test]
    fn configure_is_idempotent_and_default_purge_delay_is_positive() {
        const { assert!(DEFAULT_PURGE_DELAY_MS > 0) };
        DesktopAllocator::configure();
        DesktopAllocator::configure();
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[test]
fn build_runtime_executes_spawned_tasks() {
    let runtime = super::DesktopAllocator::build_runtime().expect("build app tokio runtime");
    let value = runtime.block_on(async { tokio::spawn(async { 42usize }).await.expect("join") });
    assert_eq!(value, 42);
}
