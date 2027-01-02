mod cf;
mod cg;
mod frame;
mod link;
mod screens;

pub(crate) use cg::{bundle_id, copy_cg_records};
pub(crate) use frame::{assign_window_frame, front_window_frame};
pub(crate) use screens::list_display_infos;

/// Runs `work` on the macOS main thread within a bounded timeout, returning `None`
/// (instead of panicking or deadlocking) when headless or when the main queue is blocked.
pub(super) fn try_on_main<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    if is_main_thread() {
        return std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok();
    }
    #[cfg(test)]
    {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
    }
    #[cfg(not(test))]
    {
        hop_bounded(work)
    }
}

pub(super) fn is_main_thread() -> bool {
    unsafe { link::pthread_main_np() != 0 }
}

#[cfg(not(test))]
fn hop_bounded<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    use std::ffi::c_void;
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    const MAIN_DISPATCH_TIMEOUT: Duration = Duration::from_millis(250);

    struct HeapTask<T> {
        run: Box<dyn FnOnce() -> T + Send>,
        tx: std::sync::mpsc::SyncSender<T>,
    }

    unsafe extern "C" fn trampoline<T: Send + 'static>(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        let task = unsafe { Box::from_raw(context.cast::<HeapTask<T>>()) };
        if let Ok(value) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task.run)) {
            let _ = task.tx.send(value);
        }
    }

    let (tx, rx) = sync_channel::<T>(1);
    let boxed = Box::new(HeapTask {
        run: Box::new(work),
        tx,
    });
    let raw = Box::into_raw(boxed).cast::<c_void>();
    unsafe {
        let queue = std::ptr::addr_of!(link::_dispatch_main_q).cast_mut().cast();
        link::dispatch_async_f(queue, raw, trampoline::<T>);
    }
    rx.recv_timeout(MAIN_DISPATCH_TIMEOUT).ok()
}
