//! Windows screen pixel picker (`user32` cursor polling + `gdi32` desktop pixel sampling).
//!
//! Waits for the user to move the cursor and left-click a pixel (`VK_LBUTTON`),
//! returning `Ok(Some("#RRGGBB"))`, or `Ok(None)` when `Esc` (`VK_ESCAPE`),
//! right-click (`VK_RBUTTON`), or the 60-second timeout cancels the pick.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use std::time::Duration;

pub(crate) const PICKER_TIMEOUT: Duration = Duration::from_secs(60);
pub(crate) const CLR_INVALID: u32 = 0xFFFF_FFFF;

#[cfg(target_os = "windows")]
const POLL_INTERVAL: Duration = Duration::from_millis(12);
pub(crate) const VK_LBUTTON: i32 = 0x01;
pub(crate) const VK_RBUTTON: i32 = 0x02;
#[cfg(target_os = "windows")]
const VK_ESCAPE: i32 = 0x1B;
pub(crate) const SM_SWAPBUTTON: i32 = 23;
#[cfg(target_os = "windows")]
const SRCCOPY: u32 = 0x00CC_0020;
#[cfg(target_os = "windows")]
const CAPTUREBLT: u32 = 0x4000_0000;

/// Maps `(pick_vkey, cancel_vkey)` respecting Windows left-handed mouse setting (`SM_SWAPBUTTON`).
pub(crate) fn picker_button_vkeys(swap_buttons: bool) -> (i32, i32) {
    if swap_buttons {
        (VK_RBUTTON, VK_LBUTTON)
    } else {
        (VK_LBUTTON, VK_RBUTTON)
    }
}

/// Converts a Win32 `COLORREF` (`0x00BBGGRR`) into uppercase `#RRGGBB`, or `None` on `CLR_INVALID`.
pub(crate) fn colorref_to_hex(colorref: u32) -> Option<String> {
    if colorref == CLR_INVALID {
        return None;
    }
    let red = (colorref & 0xFF) as u8;
    let green = ((colorref >> 8) & 0xFF) as u8;
    let blue = ((colorref >> 16) & 0xFF) as u8;
    Some(format!("#{red:02X}{green:02X}{blue:02X}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PollAction {
    Pending,
    Pick,
    Cancel,
}

/// Debounces buttons that may still be held down from launching the picker action.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClickPollState {
    pick_armed: bool,
    cancel_armed: bool,
}

impl ClickPollState {
    pub(crate) fn new(lbutton_down: bool, cancel_down: bool) -> Self {
        Self {
            pick_armed: !lbutton_down,
            cancel_armed: !cancel_down,
        }
    }

    pub(crate) fn step(&mut self, lbutton_down: bool, cancel_down: bool) -> PollAction {
        if !cancel_down {
            self.cancel_armed = true;
        } else if self.cancel_armed {
            return PollAction::Cancel;
        }

        if !lbutton_down {
            self.pick_armed = true;
            PollAction::Pending
        } else if self.pick_armed {
            PollAction::Pick
        } else {
            PollAction::Pending
        }
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[cfg(target_os = "windows")]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetDC(hwnd: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn ReleaseDC(hwnd: *mut std::ffi::c_void, hdc: *mut std::ffi::c_void) -> i32;
}

#[cfg(target_os = "windows")]
#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetPixel(hdc: *mut std::ffi::c_void, x: i32, y: i32) -> u32;
    fn CreateCompatibleDC(hdc: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn DeleteDC(hdc: *mut std::ffi::c_void) -> i32;
    fn CreateCompatibleBitmap(
        hdc: *mut std::ffi::c_void,
        cx: i32,
        cy: i32,
    ) -> *mut std::ffi::c_void;
    fn SelectObject(hdc: *mut std::ffi::c_void, h: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn DeleteObject(ho: *mut std::ffi::c_void) -> i32;
    fn BitBlt(
        hdc: *mut std::ffi::c_void,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdc_src: *mut std::ffi::c_void,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
}

#[cfg(target_os = "windows")]
struct ScreenDc(*mut std::ffi::c_void);

#[cfg(target_os = "windows")]
impl Drop for ScreenDc {
    fn drop(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: `self.0` was obtained via `GetDC(NULL)`.
        unsafe {
            let _ = ReleaseDC(std::ptr::null_mut(), self.0);
        }
    }
}

#[cfg(target_os = "windows")]
fn is_vkey_down(vkey: i32) -> bool {
    // SAFETY: `GetAsyncKeyState` is thread-safe and reads high bit 0x8000 for current press state.
    let state = unsafe { GetAsyncKeyState(vkey) } as u16;
    (state & 0x8000) != 0
}

#[cfg(target_os = "windows")]
fn read_cursor_pixel_hex() -> anyhow::Result<String> {
    let mut pt = Point::default();
    // SAFETY: `pt` is a valid stack `Point`.
    if unsafe { GetCursorPos(&mut pt) } == 0 {
        anyhow::bail!("GetCursorPos failed while sampling screen color");
    }
    // SAFETY: `GetDC(NULL)` acquires a desktop screen DC released by `ScreenDc::drop`.
    let screen_dc = ScreenDc(unsafe { GetDC(std::ptr::null_mut()) });
    if screen_dc.0.is_null() {
        anyhow::bail!("GetDC(NULL) returned null while sampling screen color");
    }

    // Fast path: direct desktop `GetPixel`.
    // SAFETY: `screen_dc.0` is a valid screen HDC.
    let direct = unsafe { GetPixel(screen_dc.0, pt.x, pt.y) };
    if let Some(hex) = colorref_to_hex(direct) {
        return Ok(hex);
    }

    // Fallback for layered/composited windows: 1x1 `BitBlt` with `SRCCOPY | CAPTUREBLT`.
    // SAFETY: All GDI handles are checked for null and restored/deleted before returning.
    let blt_color = unsafe {
        let mem_dc = CreateCompatibleDC(screen_dc.0);
        if mem_dc.is_null() {
            anyhow::bail!("CreateCompatibleDC failed while sampling screen color");
        }
        let bmp = CreateCompatibleBitmap(screen_dc.0, 1, 1);
        if bmp.is_null() {
            let _ = DeleteDC(mem_dc);
            anyhow::bail!("CreateCompatibleBitmap failed while sampling screen color");
        }
        let old = SelectObject(mem_dc, bmp);
        let ok = BitBlt(
            mem_dc,
            0,
            0,
            1,
            1,
            screen_dc.0,
            pt.x,
            pt.y,
            SRCCOPY | CAPTUREBLT,
        );
        let sampled = if ok != 0 {
            GetPixel(mem_dc, 0, 0)
        } else {
            CLR_INVALID
        };
        if !old.is_null() {
            let _ = SelectObject(mem_dc, old);
        }
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        sampled
    };

    colorref_to_hex(blt_color)
        .ok_or_else(|| anyhow::anyhow!("failed to read screen pixel at ({}, {})", pt.x, pt.y))
}

#[cfg(target_os = "windows")]
fn current_button_vkeys() -> (i32, i32) {
    // SAFETY: `GetSystemMetrics(SM_SWAPBUTTON)` is thread-safe and queries button-swap state.
    picker_button_vkeys(unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0)
}

#[cfg(target_os = "windows")]
pub(super) async fn sample_screen_color() -> anyhow::Result<Option<String>> {
    let deadline = tokio::time::Instant::now() + PICKER_TIMEOUT;
    let (pick_vk, cancel_vk) = current_button_vkeys();
    let mut state = ClickPollState::new(
        is_vkey_down(pick_vk),
        is_vkey_down(VK_ESCAPE) || is_vkey_down(cancel_vk),
    );

    loop {
        if tokio::time::Instant::now() >= deadline {
            return Ok(None);
        }
        let (pick_vk, cancel_vk) = current_button_vkeys();
        let pick_down = is_vkey_down(pick_vk);
        let cancel_down = is_vkey_down(VK_ESCAPE) || is_vkey_down(cancel_vk);
        match state.step(pick_down, cancel_down) {
            PollAction::Cancel => return Ok(None),
            PollAction::Pick => return read_cursor_pixel_hex().map(Some),
            PollAction::Pending => tokio::time::sleep(POLL_INTERVAL).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_to_hex_converts_win32_bgr_byte_order_and_rejects_clr_invalid() {
        assert_eq!(PICKER_TIMEOUT, Duration::from_secs(60));
        assert_eq!(colorref_to_hex(0x0000_0000).as_deref(), Some("#000000"));
        assert_eq!(colorref_to_hex(0x00FF_FFFF).as_deref(), Some("#FFFFFF"));
        // Win32 COLORREF is 0x00BBGGRR: R=0x38, G=0xBD, B=0xF8 -> 0x00F8BD38 -> #38BDF8.
        assert_eq!(colorref_to_hex(0x00F8_BD38).as_deref(), Some("#38BDF8"));
        assert_eq!(colorref_to_hex(0x0000_00FF).as_deref(), Some("#FF0000"));
        assert_eq!(colorref_to_hex(0x00FF_0000).as_deref(), Some("#0000FF"));
        assert_eq!(colorref_to_hex(CLR_INVALID), None);
    }

    #[test]
    fn click_poll_state_waits_for_initial_release_and_handles_esc_cancel() {
        assert_eq!(SM_SWAPBUTTON, 23);
        assert_eq!(picker_button_vkeys(false), (VK_LBUTTON, VK_RBUTTON));
        assert_eq!(picker_button_vkeys(true), (VK_RBUTTON, VK_LBUTTON));

        // Initial left button held down from clicking launcher item must NOT trigger immediately.
        let mut state = ClickPollState::new(true, false);
        assert_eq!(state.step(true, false), PollAction::Pending);
        assert_eq!(state.step(false, false), PollAction::Pending);
        assert_eq!(state.step(true, false), PollAction::Pick);

        // Esc / right-click cancels once armed.
        let mut esc_state = ClickPollState::new(false, true);
        assert_eq!(esc_state.step(false, true), PollAction::Pending);
        assert_eq!(esc_state.step(false, false), PollAction::Pending);
        assert_eq!(esc_state.step(false, true), PollAction::Cancel);
    }
}
