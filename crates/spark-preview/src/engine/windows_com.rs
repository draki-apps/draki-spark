//! Win32 COM + GDI bindings for `IShellItemImageFactory::GetImage` (`ole32`, `shell32`, `gdi32`).

use std::ffi::c_void;
use std::path::Path;

use super::windows::{bgra_bitmap_to_rgba_png, encode_wide_nul, win32_parsing_path};

const COINIT_APARTMENTTHREADED: u32 = 0x2;
const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;
const SIIGBF_BIGGERSIZEOK: i32 = 0x0000_0001;
const SIIGBF_THUMBNAILONLY: i32 = 0x0000_0008;
const DIB_RGB_COLORS: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

static IID_ISHELL_ITEM_IMAGE_FACTORY: Guid = Guid {
    data1: 0xbcc1_8b79,
    data2: 0xba16,
    data3: 0x442f,
    data4: [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b],
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    cx: i32,
    cy: i32,
}

#[allow(dead_code)]
#[repr(C)]
struct IShellItemImageFactoryVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_image: unsafe extern "system" fn(*mut c_void, Size, i32, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct IShellItemImageFactory {
    lp_vtbl: *const IShellItemImageFactoryVtbl,
}

#[allow(dead_code)]
#[repr(C)]
#[derive(Default)]
struct Bitmap {
    bm_type: i32,
    bm_width: i32,
    bm_height: i32,
    bm_width_bytes: i32,
    bm_planes: u16,
    bm_bits_pixel: u16,
    bm_bits: *mut c_void,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 3],
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(pv_reserved: *const c_void, dw_co_init: u32) -> i32;
    fn CoUninitialize();
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        psz_path: *const u16,
        pbc: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn DeleteObject(ho: *mut c_void) -> i32;
    fn GetObjectW(h: *mut c_void, c: i32, pv: *mut c_void) -> i32;
    fn GetDIBits(
        hdc: *mut c_void,
        hbm: *mut c_void,
        start: u32,
        c_lines: u32,
        lpv_bits: *mut c_void,
        lpbmi: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
}

struct ComGuard(bool);

impl ComGuard {
    fn init() -> Option<Self> {
        let hr = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        if hr >= 0 {
            Some(Self(true))
        } else if hr == RPC_E_CHANGED_MODE {
            Some(Self(false))
        } else {
            None
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        unsafe { CoUninitialize() };
    }
}

struct FactoryGuard(*mut IShellItemImageFactory);

impl Drop for FactoryGuard {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe {
            let vtbl = (*self.0).lp_vtbl;
            if !vtbl.is_null() {
                ((*vtbl).release)(self.0.cast());
            }
        }
    }
}

struct GdiBitmap(*mut c_void);

impl Drop for GdiBitmap {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

struct MemoryDc(*mut c_void);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

pub(super) fn extract_shell_thumbnail(path: &Path, edge: u32) -> Option<Vec<u8>> {
    let _com = ComGuard::init()?;
    let normalized = win32_parsing_path(&path.to_string_lossy());
    let wide = encode_wide_nul(&normalized)?;

    let mut raw_factory: *mut c_void = std::ptr::null_mut();
    let hr = unsafe {
        SHCreateItemFromParsingName(
            wide.as_ptr(),
            std::ptr::null_mut(),
            &raw const IID_ISHELL_ITEM_IMAGE_FACTORY,
            &raw mut raw_factory,
        )
    };
    if hr < 0 || raw_factory.is_null() {
        return None;
    }
    let factory = FactoryGuard(raw_factory.cast::<IShellItemImageFactory>());
    let side = i32::try_from(edge).ok()?.clamp(16, 4096);
    let mut hbm: *mut c_void = std::ptr::null_mut();
    let hr = unsafe {
        let vtbl = (*factory.0).lp_vtbl;
        if vtbl.is_null() {
            return None;
        }
        ((*vtbl).get_image)(
            factory.0.cast(),
            Size { cx: side, cy: side },
            SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY,
            &raw mut hbm,
        )
    };
    if hr < 0 || hbm.is_null() {
        return None;
    }
    let bitmap_guard = GdiBitmap(hbm);
    hbitmap_to_png(bitmap_guard.0)
}

fn hbitmap_to_png(hbm: *mut c_void) -> Option<Vec<u8>> {
    let mut bm = Bitmap::default();
    let got = unsafe {
        GetObjectW(
            hbm,
            i32::try_from(std::mem::size_of::<Bitmap>()).ok()?,
            (&raw mut bm).cast(),
        )
    };
    if got == 0 || bm.bm_width <= 0 || bm.bm_height == 0 {
        return None;
    }
    let width = u32::try_from(bm.bm_width).ok()?;
    let height = bm.bm_height.unsigned_abs();
    if width > 4096 || height > 4096 {
        return None;
    }
    let hdc = MemoryDc(unsafe { CreateCompatibleDC(std::ptr::null_mut()) });
    if hdc.0.is_null() {
        return None;
    }
    let mut bmi = BitmapInfo {
        bmi_header: BitmapInfoHeader {
            bi_size: u32::try_from(std::mem::size_of::<BitmapInfoHeader>()).ok()?,
            bi_width: bm.bm_width,
            bi_height: -i32::try_from(height).ok()?,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: 0,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [0; 3],
    };
    let byte_len = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    let mut bgra = vec![0u8; byte_len];
    let lines = unsafe {
        GetDIBits(
            hdc.0,
            hbm,
            0,
            height,
            bgra.as_mut_ptr().cast(),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines <= 0 || u32::try_from(lines).ok() != Some(height) {
        return None;
    }
    bgra_bitmap_to_rgba_png(width, height, &bgra)
}
