#![allow(unused_imports)]
use std::ffi::c_void;
use std::path::Path;

const WIDTH: usize = 1800;
const HEIGHT: usize = 520;

#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[repr(C)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

#[repr(C)]
struct CFDictionaryKeyCallBacks {
    version: isize,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
    equal: *const c_void,
    hash: *const c_void,
}

#[repr(C)]
struct CFDictionaryValueCallBacks {
    version: isize,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
    equal: *const c_void,
}

#[allow(clippy::duplicated_attributes)]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "CoreText", kind = "framework")]
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: *const c_void;
    static kCTForegroundColorAttributeName: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
    static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;

    fn CFStringCreateWithCString(
        alloc: *const c_void,
        cstr: *const i8,
        encoding: u32,
    ) -> *const c_void;
    fn CFAttributedStringCreate(
        alloc: *const c_void,
        string: *const c_void,
        attributes: *const c_void,
    ) -> *const c_void;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_call_backs: *const CFDictionaryKeyCallBacks,
        value_call_backs: *const CFDictionaryValueCallBacks,
    ) -> *const c_void;
    fn CFURLCreateFromFileSystemRepresentation(
        alloc: *const c_void,
        buffer: *const u8,
        buf_len: isize,
        is_directory: u8,
    ) -> *const c_void;
    fn CFRelease(value: *const c_void);

    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorCreate(space: *mut c_void, components: *const f64) -> *mut c_void;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
    ) -> *mut c_void;
    fn CGContextSetRGBFillColor(ctx: *mut c_void, r: f64, g: f64, b: f64, a: f64);
    fn CGContextFillRect(ctx: *mut c_void, rect: CGRect);
    fn CGContextSetTextMatrix(ctx: *mut c_void, transform: CGAffineTransform);
    fn CGContextSetTextPosition(ctx: *mut c_void, x: f64, y: f64);
    fn CGContextSetShouldAntialias(ctx: *mut c_void, value: bool);
    fn CGContextSetAllowsAntialiasing(ctx: *mut c_void, value: bool);
    fn CGBitmapContextCreateImage(ctx: *mut c_void) -> *mut c_void;
    fn CGMainDisplayID() -> u32;

    fn CTFontCreateWithName(name: *const c_void, size: f64, matrix: *const c_void)
    -> *const c_void;
    fn CTLineCreateWithAttributedString(string: *const c_void) -> *const c_void;
    fn CTLineDraw(line: *const c_void, context: *mut c_void);

    fn CGImageDestinationCreateWithURL(
        url: *const c_void,
        type_id: *const c_void,
        count: usize,
        options: *const c_void,
    ) -> *mut c_void;
    fn CGImageDestinationAddImage(dest: *mut c_void, image: *mut c_void, properties: *const c_void);
    fn CGImageDestinationFinalize(dest: *mut c_void) -> bool;
}

const UTF8: u32 = 0x0800_0100;

struct Cf(*const c_void);

impl Drop for Cf {
    fn drop(&mut self) {
        if !(!self.0.is_null()) {
            return;
        }
        unsafe { CFRelease(self.0) }
    }
}

pub(super) fn graphics_session_available() -> bool {
    unsafe { CGMainDisplayID() != 0 }
}

pub(super) fn render_ocr_sample(path: &Path) -> bool {
    let mut pixels = vec![255u8; WIDTH * HEIGHT * 4];
    let mut owned: Vec<Cf> = Vec::new();
    unsafe {
        let space = CGColorSpaceCreateDeviceRGB();
        if space.is_null() {
            return false;
        }
        owned.push(Cf(space));
        let ctx = CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            WIDTH,
            HEIGHT,
            8,
            WIDTH * 4,
            space,
            1 | (4 << 12),
        );
        if ctx.is_null() {
            return false;
        }
        owned.push(Cf(ctx));
        CGContextSetAllowsAntialiasing(ctx, true);
        CGContextSetShouldAntialias(ctx, true);
        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
        CGContextFillRect(
            ctx,
            CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: WIDTH as f64,
                    height: HEIGHT as f64,
                },
            },
        );
        let color_components = [0.0, 0.0, 0.0, 1.0];
        let color = CGColorCreate(space, color_components.as_ptr());
        if color.is_null() {
            return false;
        }
        owned.push(Cf(color));
        if !draw_line(
            ctx,
            "ERROR 404 ABC123",
            "Helvetica-Bold",
            108.0,
            70.0,
            250.0,
            color,
        ) {
            return false;
        }
        if !draw_line(ctx, "OCR86", "Helvetica-Bold", 72.0, 70.0, 120.0, color) {
            return false;
        }
        let image = CGBitmapContextCreateImage(ctx);
        if image.is_null() {
            return false;
        }
        owned.push(Cf(image));
        let path_bytes = path.as_os_str().as_encoded_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            path_bytes.as_ptr(),
            path_bytes.len() as isize,
            0,
        );
        if url.is_null() {
            return false;
        }
        owned.push(Cf(url));
        let png_type = cf_string("public.png");
        if png_type.is_null() {
            return false;
        }
        owned.push(Cf(png_type));
        let dest = CGImageDestinationCreateWithURL(url, png_type, 1, std::ptr::null());
        if dest.is_null() {
            return false;
        }
        owned.push(Cf(dest));
        CGImageDestinationAddImage(dest, image, std::ptr::null());
        CGImageDestinationFinalize(dest) && path.is_file()
    }
}

unsafe fn draw_line(
    ctx: *mut c_void,
    text: &str,
    font_name: &str,
    size: f64,
    x: f64,
    y: f64,
    color: *mut c_void,
) -> bool {
    unsafe {
        let mut owned = Vec::new();
        let font_name = cf_string(font_name);
        let text = cf_string(text);
        if font_name.is_null() || text.is_null() {
            return false;
        }
        owned.push(Cf(font_name));
        owned.push(Cf(text));
        let font = CTFontCreateWithName(font_name, size, std::ptr::null());
        if font.is_null() {
            return false;
        }
        owned.push(Cf(font));
        let keys = [kCTFontAttributeName, kCTForegroundColorAttributeName];
        let values = [font, color.cast()];
        let attrs = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            2,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        if attrs.is_null() {
            return false;
        }
        owned.push(Cf(attrs));
        let attributed = CFAttributedStringCreate(std::ptr::null(), text, attrs);
        if attributed.is_null() {
            return false;
        }
        owned.push(Cf(attributed));
        let line = CTLineCreateWithAttributedString(attributed);
        if line.is_null() {
            return false;
        }
        owned.push(Cf(line));
        CGContextSetTextMatrix(
            ctx,
            CGAffineTransform {
                a: 1.0,
                b: 0.0,
                c: 0.0,
                d: 1.0,
                tx: 0.0,
                ty: 0.0,
            },
        );
        CGContextSetRGBFillColor(ctx, 0.0, 0.0, 0.0, 1.0);
        CGContextSetTextPosition(ctx, x, y);
        CTLineDraw(line, ctx);
        true
    }
}

unsafe fn cf_string(text: &str) -> *const c_void {
    let Ok(c_text) = std::ffi::CString::new(text) else {
        return std::ptr::null();
    };
    unsafe { CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), UTF8) }
}
