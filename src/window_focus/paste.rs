#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const INPUT_KEYBOARD: u32 = 1;
#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const KEYEVENTF_KEYUP: u32 = 0x0002;
#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const VK_CONTROL: u16 = 0x11;
#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const VK_V: u16 = 0x56;

#[cfg(target_os = "linux")]
const PASTE_CMD_TIMEOUT: Duration = Duration::from_millis(300);

#[cfg(any(target_os = "windows", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(in crate::window_focus) struct MouseInput {
    pub dx: i32,
    pub dy: i32,
    pub mouse_data: u32,
    pub flags: u32,
    pub time: u32,
    pub extra_info: usize,
}

#[cfg(any(target_os = "windows", test))]
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::window_focus) struct KeybdInput {
    pub vk: u16,
    pub scan: u16,
    pub flags: u32,
    pub time: u32,
    pub extra_info: usize,
}

#[cfg(any(target_os = "windows", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(in crate::window_focus) union InputPayload {
    pub mouse: MouseInput,
    pub keybd: KeybdInput,
}

#[cfg(any(target_os = "windows", test))]
#[repr(C)]
#[derive(Clone, Copy)]
pub(in crate::window_focus) struct WinInput {
    pub input_type: u32,
    pub payload: InputPayload,
}

#[cfg(all(any(target_os = "windows", test), target_pointer_width = "64"))]
const _: () = assert!(std::mem::size_of::<WinInput>() == 40);

#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const fn key_event(vk: u16, flags: u32) -> WinInput {
    WinInput {
        input_type: INPUT_KEYBOARD,
        payload: InputPayload {
            keybd: KeybdInput {
                vk,
                scan: 0,
                flags,
                time: 0,
                extra_info: 0,
            },
        },
    }
}

#[cfg(any(target_os = "windows", test))]
pub(in crate::window_focus) const fn build_ctrl_v_inputs() -> [WinInput; 4] {
    [
        key_event(VK_CONTROL, 0),
        key_event(VK_V, 0),
        key_event(VK_V, KEYEVENTF_KEYUP),
        key_event(VK_CONTROL, KEYEVENTF_KEYUP),
    ]
}

#[cfg(any(target_os = "linux", test))]
pub(in crate::window_focus) fn linux_paste_candidates(
    wayland: bool,
) -> &'static [(&'static str, &'static [&'static str])] {
    const WAYLAND_ORDER: &[(&str, &[&str])] = &[
        ("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"]),
        ("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"]),
        ("xdotool", &["key", "--clearmodifiers", "ctrl+v"]),
    ];
    const X11_ORDER: &[(&str, &[&str])] = &[
        ("xdotool", &["key", "--clearmodifiers", "ctrl+v"]),
        ("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"]),
        ("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"]),
    ];
    if wayland { WAYLAND_ORDER } else { X11_ORDER }
}

/// Restores focus to the captured pre-summon window before pasting.
#[cfg(any(target_os = "windows", target_os = "linux", test))]
pub fn restore_previous_focus() -> bool {
    spark_core::SummonContext::restore_last_focus()
}

/// Synthesizes a platform paste shortcut (`Ctrl+V` on Windows/Linux).
#[cfg(any(target_os = "windows", target_os = "linux", test))]
pub fn synthesize_paste_keystroke() -> bool {
    #[cfg(target_os = "windows")]
    {
        send_ctrl_v_windows()
    }
    #[cfg(target_os = "linux")]
    {
        send_ctrl_v_linux()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        false
    }
}

#[cfg(target_os = "windows")]
fn send_ctrl_v_windows() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendInput(count: u32, inputs: *const WinInput, size: i32) -> u32;
    }

    let inputs = build_ctrl_v_inputs();
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<WinInput>() as i32,
        )
    };
    sent == inputs.len() as u32
}

#[cfg(target_os = "linux")]
fn send_ctrl_v_linux() -> bool {
    let wayland = super::linux::is_wayland_env(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
    );
    for (program, args) in linux_paste_candidates(wayland) {
        if run_paste_helper(program, args) {
            return true;
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn run_paste_helper(program: &str, args: &[&str]) -> bool {
    use std::process::{Command, Stdio};

    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() >= PASTE_CMD_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(8)),
            Err(_) => return false,
        }
    }
}
