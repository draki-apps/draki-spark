//! `NSColorSampler` eyedropper. The sampler does not request Screen Recording permission.

use std::ffi::{c_char, c_void};
use std::sync::Mutex;

use tokio::sync::oneshot;

use crate::eyedropper::srgb_components_to_hex;

const BLOCK_HAS_COPY_DISPOSE: i32 = 1 << 25;

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
    copy: unsafe extern "C" fn(*mut c_void, *mut c_void),
    dispose: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
struct SamplerBlock {
    isa: *mut c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut SamplerBlock, *mut c_void),
    descriptor: *const BlockDescriptor,
    context: *mut SamplerContext,
}

struct SamplerContext {
    sender: Mutex<Option<oneshot::Sender<anyhow::Result<Option<String>>>>>,
    sampler: *mut c_void,
}

#[allow(clippy::duplicated_attributes)]
#[link(name = "objc", kind = "dylib")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "System", kind = "dylib")]
unsafe extern "C" {
    static _NSConcreteStackBlock: c_void;
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(
        queue: *mut c_void,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn _Block_copy(block: *const c_void) -> *mut c_void;
    fn _Block_release(block: *const c_void);
}

static BLOCK_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
    reserved: 0,
    size: std::mem::size_of::<SamplerBlock>(),
    copy: copy_block,
    dispose: dispose_block,
};

pub(super) async fn pick_color() -> anyhow::Result<Option<String>> {
    let (sender, receiver) = oneshot::channel();
    let context = Box::new(SamplerContext {
        sender: Mutex::new(Some(sender)),
        sampler: std::ptr::null_mut(),
    });
    unsafe {
        let queue = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
        dispatch_async_f(queue, Box::into_raw(context).cast(), present_sampler);
    }
    match receiver.await {
        Ok(result) => result,
        Err(_closed) => Ok(None),
    }
}

unsafe extern "C" fn present_sampler(raw: *mut c_void) {
    if raw.is_null() {
        return;
    }
    unsafe {
        let pool = objc_autoreleasePoolPush();
        show_sampler(raw.cast());
        objc_autoreleasePoolPop(pool);
    }
}

unsafe fn show_sampler(context: *mut SamplerContext) {
    unsafe {
        let class = objc_getClass(c"NSColorSampler".as_ptr());
        if class.is_null() {
            fail(
                context,
                "NSColorSampler is unavailable on this macOS version",
            );
            return;
        }
        let sampler = msg0(msg0(class, selector(c"alloc")), selector(c"init"));
        if sampler.is_null() {
            fail(context, "failed to create NSColorSampler");
            return;
        }
        (*context).sampler = sampler;
        let mut stack = SamplerBlock {
            isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
            flags: BLOCK_HAS_COPY_DISPOSE,
            reserved: 0,
            invoke: invoke_pick,
            descriptor: &BLOCK_DESCRIPTOR,
            context,
        };
        let copied = _Block_copy(std::ptr::addr_of_mut!(stack).cast());
        if copied.is_null() {
            fail(context, "failed to copy the eyedropper block");
            return;
        }
        msg_void1(
            sampler,
            selector(c"showSamplerWithSelectionHandler:"),
            copied,
        );
        _Block_release(copied);
    }
}

unsafe extern "C" fn copy_block(dst: *mut c_void, src: *mut c_void) {
    if dst.is_null() || src.is_null() {
        return;
    }
    unsafe {
        let dst = &mut *dst.cast::<SamplerBlock>();
        let src = &mut *src.cast::<SamplerBlock>();
        dst.context = src.context;
        src.context = std::ptr::null_mut();
    }
}

unsafe extern "C" fn dispose_block(block: *mut c_void) {
    if block.is_null() {
        return;
    }
    unsafe {
        let block = &mut *block.cast::<SamplerBlock>();
        if block.context.is_null() {
            return;
        }
        let context = Box::from_raw(block.context);
        block.context = std::ptr::null_mut();
        release_object(context.sampler);
    }
}

unsafe extern "C" fn invoke_pick(block: *mut SamplerBlock, ns_color: *mut c_void) {
    if block.is_null() {
        return;
    }
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let context = (*block).context;
        if !context.is_null() {
            let result = if ns_color.is_null() {
                Ok(None)
            } else {
                read_srgb_hex(ns_color).map(Some)
            };
            send_result(&*context, result);
        }
        objc_autoreleasePoolPop(pool);
    }
}

unsafe fn read_srgb_hex(ns_color: *mut c_void) -> anyhow::Result<String> {
    unsafe {
        let spaces = objc_getClass(c"NSColorSpace".as_ptr());
        if spaces.is_null() {
            anyhow::bail!("NSColorSpace is unavailable");
        }
        let mut converted = msg1(
            ns_color,
            selector(c"colorUsingColorSpace:"),
            msg0(spaces, selector(c"sRGBColorSpace")),
        );
        if converted.is_null() {
            converted = msg1(
                ns_color,
                selector(c"colorUsingColorSpace:"),
                msg0(spaces, selector(c"deviceRGBColorSpace")),
            );
        }
        if converted.is_null() {
            anyhow::bail!("failed to convert the sampled color to sRGB");
        }
        let mut red = 0.0_f64;
        let mut green = 0.0_f64;
        let mut blue = 0.0_f64;
        let mut alpha = 0.0_f64;
        msg_rgba(
            converted,
            selector(c"getRed:green:blue:alpha:"),
            &mut red,
            &mut green,
            &mut blue,
            &mut alpha,
        );
        let _ = alpha;
        Ok(srgb_components_to_hex(red, green, blue))
    }
}

fn send_result(context: &SamplerContext, result: anyhow::Result<Option<String>>) {
    let sender = context
        .sender
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(sender) = sender {
        let _ = sender.send(result);
    }
}

unsafe fn fail(context: *mut SamplerContext, message: &str) {
    if context.is_null() {
        return;
    }
    unsafe {
        let context = Box::from_raw(context);
        release_object(context.sampler);
        send_result(&context, Err(anyhow::anyhow!("{message}")));
    }
}

unsafe fn release_object(object: *mut c_void) {
    if object.is_null() {
        return;
    }
    unsafe { msg_void0(object, selector(c"release")) }
}

unsafe fn selector(name: &std::ffi::CStr) -> *const c_void {
    unsafe { sel_registerName(name.as_ptr()) }
}

unsafe fn msg0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
    if recv.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel)
    }
}

unsafe fn msg1(recv: *mut c_void, sel: *const c_void, arg: *mut c_void) -> *mut c_void {
    if recv.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void) -> *mut c_void;
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel, arg)
    }
}

unsafe fn msg_void0(recv: *mut c_void, sel: *const c_void) {
    if recv.is_null() {
        return;
    }
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void);
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel);
    }
}

unsafe fn msg_void1(recv: *mut c_void, sel: *const c_void, arg: *mut c_void) {
    if recv.is_null() {
        return;
    }
    unsafe {
        type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void);
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel, arg);
    }
}

unsafe fn msg_rgba(
    recv: *mut c_void,
    sel: *const c_void,
    red: *mut f64,
    green: *mut f64,
    blue: *mut f64,
    alpha: *mut f64,
) {
    if recv.is_null() {
        return;
    }
    unsafe {
        type Msg = unsafe extern "C" fn(
            *mut c_void,
            *const c_void,
            *mut f64,
            *mut f64,
            *mut f64,
            *mut f64,
        );
        let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
        msg(recv, sel, red, green, blue, alpha);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_copy_transfers_context_and_dispose_drops_it_once() {
        let (sender, mut receiver) = oneshot::channel::<anyhow::Result<Option<String>>>();
        let context = Box::new(SamplerContext {
            sender: Mutex::new(Some(sender)),
            sampler: std::ptr::null_mut(),
        });
        let mut stack = SamplerBlock {
            isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
            flags: BLOCK_HAS_COPY_DISPOSE,
            reserved: 0,
            invoke: invoke_pick,
            descriptor: &BLOCK_DESCRIPTOR,
            context: Box::into_raw(context),
        };
        let copied = unsafe { _Block_copy(std::ptr::addr_of_mut!(stack).cast()) };
        assert!(!copied.is_null());
        assert!(stack.context.is_null());
        unsafe { _Block_release(copied) };
        match receiver.try_recv() {
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {}
            other => panic!("sampler context was not disposed: {other:?}"),
        }
    }

    #[test]
    fn null_color_handler_reports_cancel_without_leaking() {
        let (sender, mut receiver) = oneshot::channel::<anyhow::Result<Option<String>>>();
        let context = Box::new(SamplerContext {
            sender: Mutex::new(Some(sender)),
            sampler: std::ptr::null_mut(),
        });
        let mut block = SamplerBlock {
            isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast_mut(),
            flags: BLOCK_HAS_COPY_DISPOSE,
            reserved: 0,
            invoke: invoke_pick,
            descriptor: &BLOCK_DESCRIPTOR,
            context: Box::into_raw(context),
        };
        unsafe { invoke_pick(&mut block, std::ptr::null_mut()) };
        match receiver.try_recv() {
            Ok(Ok(None)) => {}
            other => panic!("unexpected sampler result: {other:?}"),
        }
        unsafe { dispose_block(std::ptr::addr_of_mut!(block).cast()) };
        assert!(block.context.is_null());
    }
}
