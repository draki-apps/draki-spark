#![allow(unused_imports)]
use crate::ocr::guard::{
    MAX_OCR_IMAGE_BYTES, MAX_RAW_PASTEBOARD_BYTES, dimensions_within_ocr_bounds,
    validate_clipboard_png_bytes,
};

#[allow(unused_imports)]
use super::*;

pub fn read_clipboard_png() -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        if pthread_main_np() != 0 {
            return read_clipboard_png_now();
        }
    }
    #[cfg(test)]
    {
        read_clipboard_png_now()
    }
    #[cfg(not(test))]
    {
        dispatch_read()
    }
}

#[cfg(not(test))]
pub(super) fn dispatch_read() -> Option<(Vec<u8>, u32, u32)> {
    struct Job {
        slot: *mut Option<(Vec<u8>, u32, u32)>,
    }

    unsafe extern "C" fn trampoline(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        unsafe {
            let job = &*context.cast::<Job>();
            if !job.slot.is_null() {
                *job.slot = read_clipboard_png_now();
            }
        }
    }

    let mut slot = None;
    let mut job = Job {
        slot: std::ptr::null_mut(),
    };
    job.slot = &mut slot;
    unsafe {
        let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
        dispatch_sync_f(queue, (&mut job as *mut Job).cast(), trampoline);
    }
    slot
}

pub(super) fn read_clipboard_png_now() -> Option<(Vec<u8>, u32, u32)> {
    let _pool = AutoreleasePool::new().ok()?;
    unsafe { read_pasteboard_png() }
}

pub(super) unsafe fn read_pasteboard_png() -> Option<(Vec<u8>, u32, u32)> {
    unsafe {
        let pasteboard = msg0(class(c"NSPasteboard").ok()?, sel(c"generalPasteboard"));
        if pasteboard.is_null() {
            return None;
        }
        let types = msg0(pasteboard, sel(c"types"));
        let png_type = ns_string(c"public.png")?;
        let tiff_type = ns_string(c"public.tiff")?;
        let mut data = std::ptr::null_mut();
        if !types.is_null() && msg_bool(types, sel(c"containsObject:"), png_type) {
            data = msg1(pasteboard, sel(c"dataForType:"), png_type);
        }
        if data.is_null() && !types.is_null() && msg_bool(types, sel(c"containsObject:"), tiff_type)
        {
            data = msg1(pasteboard, sel(c"dataForType:"), tiff_type);
        }
        let _image = if data.is_null() {
            let image_class = class(c"NSImage").ok()?;
            if !msg_bool(image_class, sel(c"canInitWithPasteboard:"), pasteboard) {
                return None;
            }
            let image = msg1(
                msg0(image_class, sel(c"alloc")),
                sel(c"initWithPasteboard:"),
                pasteboard,
            );
            if image.is_null() {
                return None;
            }
            let retained = Retained::new(image);
            data = msg0(retained.get(), sel(c"TIFFRepresentation"));
            if data.is_null() {
                return None;
            }
            Some(retained)
        } else {
            None
        };
        let raw_len = msg_usize_ret(data, sel(c"length"));
        if raw_len == 0 || raw_len > MAX_RAW_PASTEBOARD_BYTES {
            return None;
        }
        let rep = msg1(
            class(c"NSBitmapImageRep").ok()?,
            sel(c"imageRepWithData:"),
            data,
        );
        if rep.is_null() {
            return None;
        }
        let width = dimension(msg_isize_ret(rep, sel(c"pixelsWide")));
        let height = dimension(msg_isize_ret(rep, sel(c"pixelsHigh")));
        if !dimensions_within_ocr_bounds(width, height) {
            return None;
        }
        let properties = msg0(class(c"NSDictionary").ok()?, sel(c"dictionary"));
        let encoded = msg_usize_obj(
            rep,
            sel(c"representationUsingType:properties:"),
            4,
            properties,
        );
        let bytes = data_to_vec_bounded(
            if encoded.is_null() { data } else { encoded },
            MAX_OCR_IMAGE_BYTES as usize,
        )?;
        validate_clipboard_png_bytes(bytes)
    }
}
