use std::cell::Cell;

thread_local! {
    static PREVIEW_DEPTH: Cell<u32> = const { Cell::new(0) };
    static OCR_DEPTH: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn preview_depth() -> u32 {
    PREVIEW_DEPTH.with(Cell::get)
}

pub(super) fn ocr_depth() -> u32 {
    OCR_DEPTH.with(Cell::get)
}

pub(super) struct PreviewGuard {
    previous: u32,
}

impl PreviewGuard {
    pub(super) fn enter() -> Self {
        let previous = preview_depth();
        PREVIEW_DEPTH.with(|cell| cell.set(previous.saturating_add(1)));
        Self { previous }
    }
}

impl Drop for PreviewGuard {
    fn drop(&mut self) {
        PREVIEW_DEPTH.with(|cell| cell.set(self.previous));
    }
}

pub(super) struct OcrGuard {
    previous: u32,
}

impl OcrGuard {
    pub(super) fn enter() -> Self {
        let previous = ocr_depth();
        OCR_DEPTH.with(|cell| cell.set(previous.saturating_add(1)));
        Self { previous }
    }
}

impl Drop for OcrGuard {
    fn drop(&mut self) {
        OCR_DEPTH.with(|cell| cell.set(self.previous));
    }
}

pub(super) fn current_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

pub(super) fn block_on<F>(future: F) -> F::Output
where
    F: std::future::Future,
{
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
            return tokio::task::block_in_place(|| handle.block_on(future));
        }
        return handle.block_on(future);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("create plugin provider runtime");
    runtime.block_on(future)
}
