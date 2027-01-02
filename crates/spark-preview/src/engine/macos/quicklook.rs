#![allow(unused_imports)]
#[allow(unused_imports)]
use super::*;

pub(super) fn quicklook_now(path: &Path) -> Option<Vec<u8>> {
    load_frameworks();
    if unsafe { pthread_main_np() } != 0 {
        return None;
    }
    let _pool = AutoreleasePool::new()?;
    let url = file_url(path)?;
    if let Some(png) = quicklook_xpc_png(url) {
        return Some(png);
    }
    // Fallback to in-process AppKit NSImage vector/bitmap decoding (SVG, ICNS, PSD, TIFF)
    // when QuickLookThumbnailing's XPC agent is unavailable or sandbox-restricted.
    unsafe { nsimage_url_png(url) }
}

fn quicklook_xpc_png(url: *mut c_void) -> Option<Vec<u8>> {
    let request = unsafe {
        let request = msg_ql_init(
            msg0(class(c"QLThumbnailGenerationRequest")?, sel(c"alloc")),
            sel(c"initWithFileAtURL:size:scale:representationTypes:"),
            url,
            CGSize {
                width: 512.0,
                height: 512.0,
            },
            2.0,
            4,
        );
        if request.is_null() {
            return None;
        }
        let icon = sel(c"setIconMode:");
        if msg_bool(request, sel(c"respondsToSelector:"), icon) {
            msg_set_bool(request, icon, objc_no());
        }
        Retained(request)
    };
    let slot = Arc::new(RenderSlot {
        done: AtomicBool::new(false),
        success: AtomicBool::new(false),
        run_loop: RunLoopSlot::new(),
        png: Mutex::new(Vec::new()),
    });
    slot.run_loop.store(unsafe { CFRunLoopGetCurrent() });
    let _clear_run_loop = ClearRunLoop(&slot.run_loop);
    let mut block = ThumbBlock {
        isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast(),
        flags: BLOCK_HAS_COPY_DISPOSE | BLOCK_HAS_SIGNATURE,
        reserved: 0,
        invoke: on_thumbnail,
        descriptor: std::ptr::addr_of!(THUMB_DESCRIPTOR),
        slot: Arc::as_ptr(&slot),
    };
    let generator = unsafe { msg0(class(c"QLThumbnailGenerator")?, sel(c"sharedGenerator")) };
    if generator.is_null() {
        return None;
    }
    unsafe {
        msg_void2(
            generator,
            sel(c"generateBestRepresentationForRequest:completionHandler:"),
            request.0,
            (&raw mut block).cast(),
        );
    }
    let started = Instant::now();
    while !slot.done.load(Ordering::Acquire) {
        if started.elapsed() >= RENDER_TIMEOUT {
            break;
        }
        let remain = (RENDER_TIMEOUT - started.elapsed()).as_secs_f64().min(0.05);
        unsafe {
            let mode = kCFRunLoopDefaultMode;
            if mode.is_null() {
                std::thread::sleep(Duration::from_millis(20));
            } else {
                let _ = CFRunLoopRunInMode(mode, remain, 1);
            }
        }
    }
    if !slot.success.load(Ordering::Acquire) {
        return None;
    }
    let png = std::mem::take(&mut *slot.png.lock().unwrap_or_else(|err| err.into_inner()));
    (png.len() as u64 <= super::super::MAX_DIRECT_IMAGE_BYTES
        && png.starts_with(b"\x89PNG\r\n\x1a\n"))
    .then_some(png)
}

unsafe fn nsimage_url_png(url: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        let image = msg1(
            msg0(class(c"NSImage")?, sel(c"alloc")),
            sel(c"initWithContentsOfURL:"),
            url,
        );
        if image.is_null() {
            return None;
        }
        let image = Retained(image);
        let size = msg_size(image.0, sel(c"size"));
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width <= 0.0
            || size.height <= 0.0
        {
            return None;
        }
        let png = nsimage_png(image.0)?;
        (png.len() as u64 <= super::super::MAX_DIRECT_IMAGE_BYTES
            && png.starts_with(b"\x89PNG\r\n\x1a\n"))
        .then_some(png)
    }
}

pub(super) fn media_info_now(path: &Path) -> Option<(u64, u32, u32)> {
    load_frameworks();
    let _pool = AutoreleasePool::new()?;
    let url = file_url(path)?;
    unsafe {
        let asset = msg2(
            class(c"AVURLAsset")?,
            sel(c"URLAssetWithURL:options:"),
            url,
            std::ptr::null_mut(),
        );
        if asset.is_null() {
            return None;
        }
        let seconds = CMTimeGetSeconds(msg_cmtime(asset, sel(c"duration")));
        let duration_ms = if seconds.is_finite() && seconds > 0.0 {
            (seconds * 1000.0).round() as u64
        } else {
            0
        };
        let mut width = 0u32;
        let mut height = 0u32;
        let media = ns_string(c"vide")?;
        let tracks = msg1(asset, sel(c"tracksWithMediaType:"), media);
        if !tracks.is_null() && msg_usize(tracks, sel(c"count")) > 0 {
            let track = msg_usize_obj(tracks, sel(c"objectAtIndex:"), 0);
            if !track.is_null() {
                let size = msg_size(track, sel(c"naturalSize"));
                let mut frame_w = size.width.abs();
                let mut frame_h = size.height.abs();
                let transform = msg_transform(track, sel(c"preferredTransform"));
                if transform.b.abs() > transform.a.abs() {
                    std::mem::swap(&mut frame_w, &mut frame_h);
                }
                if frame_w.is_finite()
                    && frame_h.is_finite()
                    && frame_w > 0.0
                    && frame_h > 0.0
                    && frame_w < 100_000.0
                    && frame_h < 100_000.0
                {
                    width = frame_w.round() as u32;
                    height = frame_h.round() as u32;
                }
            }
        }
        Some((duration_ms, width, height))
    }
}

pub(super) unsafe extern "C" fn block_copy(_dst: *mut c_void, src: *const c_void) {
    if src.is_null() {
        return;
    }
    unsafe {
        let block = &*src.cast::<ThumbBlock>();
        if !block.slot.is_null() {
            Arc::increment_strong_count(block.slot);
        }
    }
}

pub(super) unsafe extern "C" fn block_dispose(src: *const c_void) {
    if src.is_null() {
        return;
    }
    unsafe {
        let block = &*src.cast::<ThumbBlock>();
        if !block.slot.is_null() {
            Arc::decrement_strong_count(block.slot);
        }
    }
}

pub(super) unsafe extern "C" fn on_thumbnail(
    block: *mut ThumbBlock,
    rep: *mut c_void,
    _error: *mut c_void,
) {
    if block.is_null() {
        return;
    }
    unsafe {
        let slot_ptr = (*block).slot;
        if slot_ptr.is_null() {
            return;
        }
        let slot = &*slot_ptr;
        let _pool = AutoreleasePool::new();
        if !rep.is_null()
            && let Some(bytes) = representation_png(rep)
        {
            *slot.png.lock().unwrap_or_else(|err| err.into_inner()) = bytes;
            slot.success.store(true, Ordering::Release);
        }
        slot.done.store(true, Ordering::Release);
        slot.run_loop.wake_if_present();
    }
}

pub(super) unsafe fn representation_png(rep: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        let image = msg0(rep, sel(c"CGImage"));
        if !image.is_null() {
            let retained = CGImageRetain(image);
            let _image = Cf(retained);
            if let Some(bytes) = cgimage_png(retained) {
                return Some(bytes);
            }
        }
        let nsimage = msg0(rep, sel(c"NSImage"));
        if nsimage.is_null() {
            None
        } else {
            nsimage_png(nsimage)
        }
    }
}

pub(super) unsafe fn cgimage_png(image: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        if image.is_null() {
            return None;
        }
        let data = CFDataCreateMutable(std::ptr::null(), 0);
        if data.is_null() {
            return None;
        }
        let _data = Cf(data);
        let kind = cf_string("public.png")?;
        let _kind = Cf(kind);
        let dest = CGImageDestinationCreateWithData(data, kind, 1, std::ptr::null());
        if dest.is_null() {
            return None;
        }
        let _dest = Cf(dest);
        CGImageDestinationAddImage(dest, image, std::ptr::null());
        if !CGImageDestinationFinalize(dest) {
            return None;
        }
        let ptr = CFDataGetBytePtr(data);
        let len = CFDataGetLength(data);
        if ptr.is_null() || len <= 0 || (len as u64) > super::super::MAX_DIRECT_IMAGE_BYTES {
            return None;
        }
        Some(std::slice::from_raw_parts(ptr, len as usize).to_vec())
    }
}

pub(super) unsafe fn nsimage_png(image: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        let tiff = msg0(image, sel(c"TIFFRepresentation"));
        if tiff.is_null() {
            return None;
        }
        let rep = msg1(class(c"NSBitmapImageRep")?, sel(c"imageRepWithData:"), tiff);
        if rep.is_null() {
            return None;
        }
        let properties = msg0(class(c"NSDictionary")?, sel(c"dictionary"));
        let encoded = msg_usize_id(
            rep,
            sel(c"representationUsingType:properties:"),
            4,
            properties,
        );
        let data = if encoded.is_null() { tiff } else { encoded };
        data_bytes(data)
    }
}

pub(super) unsafe fn data_bytes(data: *mut c_void) -> Option<Vec<u8>> {
    unsafe {
        if data.is_null() {
            return None;
        }
        let len = msg_usize(data, sel(c"length"));
        if len == 0 || (len as u64) > super::super::MAX_DIRECT_IMAGE_BYTES {
            return None;
        }
        let bytes = msg0(data, sel(c"bytes")) as *const u8;
        if bytes.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(bytes, len).to_vec())
    }
}
