//! Win32 `IShellItemImageFactory` + GDI `GetDIBits` native 64×64 icon extraction.

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;

use super::png::{bgra_to_rgba_in_place, encode_rgba_png};

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    cx: i32,
    cy: i32,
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
#[derive(Default)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_xpels: i32,
    bi_ypels: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
#[derive(Default)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 3],
}

#[allow(dead_code)]
#[repr(C)]
struct FactoryVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_image: unsafe extern "system" fn(*mut c_void, Size, i32, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct Factory {
    vtbl: *const FactoryVtbl,
}

const IID_FACTORY: Guid = Guid(
    0xbcc1_8b79,
    0xba16,
    0x442f,
    [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b],
);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
    fn CoUninitialize();
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        pbc: *mut c_void,
        riid: *const Guid,
        ppv: *mut *mut c_void,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(h: *mut c_void, c: i32, pv: *mut c_void) -> i32;
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn DeleteObject(ho: *mut c_void) -> i32;
    fn GetDIBits(
        hdc: *mut c_void,
        hbm: *mut c_void,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        bmi: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
}

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if !self.0 {
            return;
        }
        unsafe { CoUninitialize() };
    }
}

pub(super) fn extract_shell_icon_png(path: &str, px: i32) -> Option<Vec<u8>> {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    unsafe {
        let hr = CoInitializeEx(null_mut(), 0x2 | 0x4);
        let _com = ComGuard(hr == 0 || hr == 1);
        let mut raw: *mut c_void = null_mut();
        if SHCreateItemFromParsingName(wide.as_ptr(), null_mut(), &IID_FACTORY, &mut raw) < 0
            || raw.is_null()
        {
            return None;
        }
        let mut hbm: *mut c_void = null_mut();
        let vtbl = (*raw.cast::<Factory>()).vtbl;
        let hr_img = ((*vtbl).get_image)(raw, Size { cx: px, cy: px }, 0x04, &mut hbm);
        let _ = ((*vtbl).release)(raw);
        if hr_img < 0 || hbm.is_null() {
            return None;
        }
        let out = hbitmap_to_png(hbm);
        let _ = DeleteObject(hbm);
        out
    }
}

unsafe fn hbitmap_to_png(hbm: *mut c_void) -> Option<Vec<u8>> {
    let mut bm = Bitmap::default();
    let sz = i32::try_from(std::mem::size_of::<Bitmap>()).ok()?;
    if unsafe { GetObjectW(hbm, sz, (&raw mut bm).cast()) } == 0 {
        return None;
    }
    let w = u32::try_from(bm.bm_width).ok()?;
    let h = bm.bm_height.unsigned_abs();
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let h_i32 = i32::try_from(h).ok()?;
    let mut pixels = vec![0_u8; (w as usize) * (h as usize) * 4];
    let mut bmi = BitmapInfo {
        header: BitmapInfoHeader {
            bi_size: u32::try_from(std::mem::size_of::<BitmapInfoHeader>()).ok()?,
            bi_width: bm.bm_width,
            bi_height: -h_i32,
            bi_planes: 1,
            bi_bit_count: 32,
            ..BitmapInfoHeader::default()
        },
        colors: [0; 3],
    };
    let hdc = unsafe { CreateCompatibleDC(null_mut()) };
    if hdc.is_null() {
        return None;
    }
    let copied = unsafe { GetDIBits(hdc, hbm, 0, h, pixels.as_mut_ptr().cast(), &raw mut bmi, 0) };
    let _ = unsafe { DeleteDC(hdc) };
    if u32::try_from(copied).ok() != Some(h) {
        return None;
    }
    bgra_to_rgba_in_place(&mut pixels);
    encode_rgba_png(w, h, &pixels)
}
