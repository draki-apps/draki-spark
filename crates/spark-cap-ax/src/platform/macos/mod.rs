mod cf;
mod cg;
mod frame;
mod link;
mod screens;

pub(crate) use cg::{bundle_id, copy_cg_records};
pub(crate) use frame::{assign_window_frame, front_window_frame};
pub(crate) use screens::list_display_infos;

pub(super) fn on_main<T: Send>(work: impl FnOnce() -> T + Send + 'static) -> T {
    if is_main_thread() {
        return work();
    }
    #[cfg(test)]
    {
        work()
    }
    #[cfg(not(test))]
    {
        hop(work)
    }
}

pub(super) fn is_main_thread() -> bool {
    unsafe { link::pthread_main_np() != 0 }
}

#[cfg(not(test))]
fn hop<T: Send>(work: impl FnOnce() -> T + Send + 'static) -> T {
    use std::ffi::c_void;

    struct Slot<T> {
        run: Option<Box<dyn FnOnce() -> T + Send>>,
        result: Option<T>,
    }

    unsafe extern "C" fn trampoline<T: Send>(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        let slot = unsafe { &mut *context.cast::<Slot<T>>() };
        if let Some(run) = slot.run.take() {
            slot.result = Some(run());
        }
    }

    let mut slot = Slot {
        run: Some(Box::new(work)),
        result: None,
    };
    unsafe {
        let queue = std::ptr::addr_of!(link::_dispatch_main_q).cast_mut().cast();
        link::dispatch_sync_f(queue, (&raw mut slot).cast(), trampoline::<T>);
    }
    slot.result.unwrap_or_else(|| {
        panic!("dispatch_sync_f did not run the window layout on the main thread")
    })
}
