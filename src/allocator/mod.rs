//! Desktop mimalloc global allocator configuration, matching FastNet.

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
const DEFAULT_PURGE_DELAY_MS: i16 = 100;

// `libmimalloc-sys` 0.1.49 omits the `mi_option_purge_delay` binding; in
// mimalloc v3 `mimalloc.h` it immediately precedes `mi_option_use_numa_nodes` (16).
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
const MI_OPTION_PURGE_DELAY: libmimalloc_sys::mi_option_t =
    libmimalloc_sys::mi_option_use_numa_nodes - 1;

#[cfg(test)]
mod tests;

pub(crate) struct DesktopAllocator;

impl DesktopAllocator {
    /// Configures mimalloc's default arena purge delay before worker threads spawn.
    pub(crate) fn configure() {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        {
            static INIT: std::sync::Once = std::sync::Once::new();
            INIT.call_once(|| {
                if std::env::var_os("MIMALLOC_PURGE_DELAY").is_none() {
                    // SAFETY: Called once via `Once` during startup before worker threads spawn;
                    // `MI_OPTION_PURGE_DELAY` matches mimalloc v3's `mi_option_purge_delay`.
                    unsafe {
                        libmimalloc_sys::mi_option_set(
                            MI_OPTION_PURGE_DELAY,
                            std::ffi::c_long::from(DEFAULT_PURGE_DELAY_MS),
                        );
                    }
                }
            });
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    pub(crate) fn collect_idle() {
        // SAFETY: `mi_collect(false)` is thread-safe and only purges arenas whose
        // purge delay has already expired.
        unsafe {
            libmimalloc_sys::mi_collect(false);
        }
    }

    /// Builds a multi-threaded Tokio runtime whose worker threads collect idle
    /// mimalloc arenas when parked.
    pub(crate) fn build_runtime() -> std::io::Result<tokio::runtime::Runtime> {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(2).thread_name("spark").enable_all();
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        builder.on_thread_park(Self::collect_idle);
        builder.build()
    }
}
