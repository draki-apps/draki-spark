//! macOS Accessibility and CoreGraphics helpers with no third-party crates.
//!
//! Owned CoreFoundation values are wrapped in `CfRef` and released exactly once.
//! Other platforms compile the same Rust API and report [`PlatformAccess::Unsupported`].

use std::time::{Duration, Instant};

use spark_core::{ItemAction, ItemKind, SearchItem};

use crate::util::{self, ItemDraft};

pub(crate) const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[cfg(target_os = "macos")]
pub(crate) const MENU_WALK_TIMEOUT: Duration = Duration::from_millis(250);
pub(crate) const MENU_MAX_DEPTH: usize = 5;
pub(crate) const MENU_MAX_NODES: usize = 800;
pub(crate) const WINDOW_SCAN_BUDGET: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum PlatformAccess {
    Ready,
    Untrusted,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum AxCallError {
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Unsupported,
    Untrusted,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CgWindow {
    pub pid: i32,
    pub owner: String,
    pub title: String,
    pub layer: i32,
    pub onscreen: bool,
    pub alpha: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxWindow {
    pub title: String,
    pub minimized: bool,
    pub subrole: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AxApp {
    pub pid: i32,
    pub app_name: String,
    pub windows: Vec<AxWindow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UiNode {
    pub role: String,
    pub title: String,
    pub enabled: bool,
    pub separator: bool,
    pub cmd_char: String,
    pub cmd_modifiers: i64,
    pub cmd_glyph: i64,
    pub cmd_virtual_key: i64,
    pub children: Vec<UiNode>,
}

impl UiNode {
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn new(role: &str, title: &str) -> Self {
        Self {
            role: role.to_owned(),
            title: title.to_owned(),
            enabled: true,
            separator: false,
            cmd_char: String::new(),
            cmd_modifiers: 0,
            cmd_glyph: 0,
            cmd_virtual_key: -1,
            children: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MenuCollect {
    pub root: UiNode,
    pub timed_out: bool,
    pub hit_node_limit: bool,
}

pub(crate) fn walk_expired(started: Instant, timeout: Duration, now: Instant) -> bool {
    now.saturating_duration_since(started) >= timeout
}

pub(crate) fn accessibility_permission_item(
    plugin_id: &str,
    icon_key: &str,
    subtitle: &str,
) -> SearchItem {
    util::draft_item(ItemDraft {
        id: format!("{plugin_id}:accessibility"),
        title: "Grant Accessibility Permission".to_owned(),
        subtitle: subtitle.to_owned(),
        kind: ItemKind::SystemSetting,
        icon_key: icon_key.to_owned(),
        path: None,
        preview_text: None,
        badge: None,
        score: 1,
        primary: ItemAction::OpenUrl {
            url: ACCESSIBILITY_SETTINGS_URL.to_owned(),
        },
        secondary: Vec::new(),
    })
}

pub(crate) fn platform_access() -> PlatformAccess {
    #[cfg(target_os = "macos")]
    {
        ffi::platform_access()
    }
    #[cfg(not(target_os = "macos"))]
    {
        PlatformAccess::Unsupported
    }
}

pub(crate) fn copy_cg_windows() -> Vec<CgWindow> {
    #[cfg(target_os = "macos")]
    {
        ffi::copy_cg_windows()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

pub(crate) fn copy_ax_app(pid: i32) -> AxApp {
    #[cfg(target_os = "macos")]
    {
        ffi::copy_ax_app(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        AxApp {
            pid,
            app_name: String::new(),
            windows: Vec::new(),
        }
    }
}

pub(crate) fn focus_window(pid: i32, index: usize, title: &str) -> Result<String, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        ffi::focus_window(pid, index, title)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, index, title);
        Err(AxCallError::Unsupported)
    }
}

pub(crate) fn collect_menu(pid: i32) -> Result<MenuCollect, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        ffi::collect_menu(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        Err(AxCallError::Unsupported)
    }
}

pub(crate) fn press_menu_path(pid: i32, path: &[usize]) -> Result<String, AxCallError> {
    #[cfg(target_os = "macos")]
    {
        ffi::press_menu_path(pid, path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, path);
        Err(AxCallError::Unsupported)
    }
}

pub(crate) fn ax_error_message(err: &AxCallError, action: &str) -> String {
    match err {
        AxCallError::Unsupported => format!("{action} is only supported on macOS"),
        AxCallError::Untrusted => {
            format!("Accessibility permission is required. Open {ACCESSIBILITY_SETTINGS_URL}")
        }
        AxCallError::Failed(detail) => {
            if detail.trim().is_empty() {
                format!("{action} failed")
            } else {
                format!("{action} failed: {detail}")
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod ffi {
    use super::{
        AxApp, AxCallError, AxWindow, CgWindow, MENU_MAX_DEPTH, MENU_MAX_NODES, MENU_WALK_TIMEOUT,
        MenuCollect, PlatformAccess, UiNode, walk_expired,
    };
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::time::Instant;

    const CF_STRING_UTF8: u32 = 0x0800_0100;
    const CF_NUMBER_SINT32: isize = 3;
    const CF_NUMBER_SINT64: isize = 4;
    const CF_NUMBER_FLOAT32: isize = 5;
    const CF_NUMBER_FLOAT64: isize = 6;
    const AX_API_DISABLED: i32 = -25211;
    const AX_ACTION_UNSUPPORTED: i32 = -25206;
    const AX_INVALID_ELEMENT: i32 = -25202;
    const AX_CANNOT_COMPLETE: i32 = -25204;

    struct CfRef(*mut c_void);

    impl CfRef {
        fn from_owned(ptr: *mut c_void) -> Option<Self> {
            if ptr.is_null() { None } else { Some(Self(ptr)) }
        }

        fn as_ptr(&self) -> *mut c_void {
            self.0
        }
    }

    impl Drop for CfRef {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0.cast()) }
        }
    }

    struct AxNames {
        role: CfRef,
        subrole: CfRef,
        title: CfRef,
        enabled: CfRef,
        children: CfRef,
        menu_bar: CfRef,
        windows: CfRef,
        minimized: CfRef,
        main_attr: CfRef,
        focused: CfRef,
        cmd_char: CfRef,
        cmd_mods: CfRef,
        cmd_glyph: CfRef,
        cmd_virtual: CfRef,
        press: CfRef,
        raise: CfRef,
    }

    impl AxNames {
        fn new() -> Option<Self> {
            Some(Self {
                role: cfstr("AXRole")?,
                subrole: cfstr("AXSubrole")?,
                title: cfstr("AXTitle")?,
                enabled: cfstr("AXEnabled")?,
                children: cfstr("AXChildren")?,
                menu_bar: cfstr("AXMenuBar")?,
                windows: cfstr("AXWindows")?,
                minimized: cfstr("AXMinimized")?,
                main_attr: cfstr("AXMain")?,
                focused: cfstr("AXFocused")?,
                cmd_char: cfstr("AXMenuItemCmdChar")?,
                cmd_mods: cfstr("AXMenuItemCmdModifiers")?,
                cmd_glyph: cfstr("AXMenuItemCmdGlyph")?,
                cmd_virtual: cfstr("AXMenuItemCmdVirtualKey")?,
                press: cfstr("AXPress")?,
                raise: cfstr("AXRaise")?,
            })
        }
    }

    struct WalkState {
        nodes: usize,
        started: Instant,
        timed_out: bool,
        hit_node_limit: bool,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
        fn CFRetain(cf: *const c_void) -> *const c_void;
        fn CFGetTypeID(cf: *const c_void) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFDictionaryGetTypeID() -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            cstr: *const c_char,
            encoding: u32,
        ) -> *mut c_void;
        fn CFStringGetLength(value: *const c_void) -> isize;
        fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
        fn CFStringGetCString(
            value: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFStringGetCStringPtr(value: *const c_void, encoding: u32) -> *const c_char;
        fn CFArrayGetCount(array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
        fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFNumberGetValue(number: *const c_void, kind: isize, value: *mut c_void) -> u8;
        fn CFBooleanGetValue(value: *const c_void) -> u8;
        static kCFBooleanTrue: *const c_void;
        static kCFBooleanFalse: *const c_void;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        static kCGWindowOwnerPID: *const c_void;
        static kCGWindowOwnerName: *const c_void;
        static kCGWindowName: *const c_void;
        static kCGWindowLayer: *const c_void;
        static kCGWindowAlpha: *const c_void;
        static kCGWindowIsOnscreen: *const c_void;
        fn CGWindowListCopyWindowInfo(option: u32, relative: u32) -> *mut c_void;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
        fn AXUIElementCopyAttributeValue(
            element: *mut c_void,
            attribute: *const c_void,
            value: *mut *const c_void,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: *mut c_void,
            attribute: *const c_void,
            value: *const c_void,
        ) -> i32;
        fn AXUIElementPerformAction(element: *mut c_void, action: *const c_void) -> i32;
        fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32) -> i32;
    }

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    pub(super) fn platform_access() -> PlatformAccess {
        let trusted = unsafe { AXIsProcessTrusted() } != 0;
        if trusted {
            PlatformAccess::Ready
        } else {
            PlatformAccess::Untrusted
        }
    }

    pub(super) fn copy_cg_windows() -> Vec<CgWindow> {
        // Exclude desktop elements. Off-screen (minimized / other Space) windows stay.
        let list_ptr = unsafe { CGWindowListCopyWindowInfo(1 << 4, 0) };
        let Some(list) = CfRef::from_owned(list_ptr) else {
            return Vec::new();
        };
        if !is_type(list.as_ptr(), array_type()) {
            return Vec::new();
        }
        let count = array_len(list.as_ptr()).min(10_000);
        let mut windows = Vec::with_capacity(count);
        for index in 0..count {
            let dict = array_at(list.as_ptr(), index);
            if !is_type(dict, dict_type()) {
                continue;
            }
            windows.push(CgWindow {
                pid: dict_i32(dict, cg_owner_pid()).unwrap_or(-1),
                owner: dict_string(dict, cg_owner_name()),
                title: dict_string(dict, cg_window_name()),
                layer: dict_i32(dict, cg_window_layer()).unwrap_or(i32::MAX),
                onscreen: dict_bool(dict, cg_window_onscreen()).unwrap_or(false),
                alpha: dict_f64(dict, cg_window_alpha()).unwrap_or(1.0),
            });
        }
        windows
    }

    pub(super) fn copy_ax_app(pid: i32) -> AxApp {
        let empty = AxApp {
            pid,
            app_name: String::new(),
            windows: Vec::new(),
        };
        if pid <= 0 {
            return empty;
        }
        let Some(app) = create_app(pid) else {
            return empty;
        };
        let Some(names) = AxNames::new() else {
            return empty;
        };
        set_timeout(app.as_ptr(), 0.12);
        let app_name = copy_string(app.as_ptr(), &names.title);
        let Some(windows) = copy_array(app.as_ptr(), &names.windows) else {
            return AxApp {
                pid,
                app_name,
                windows: Vec::new(),
            };
        };
        let count = array_len(windows.as_ptr()).min(200);
        let mut listed = Vec::with_capacity(count);
        for index in 0..count {
            let element = array_at(windows.as_ptr(), index);
            if element.is_null() {
                listed.push(AxWindow {
                    title: String::new(),
                    minimized: false,
                    subrole: String::new(),
                });
                continue;
            }
            set_timeout(element, 0.08);
            listed.push(AxWindow {
                title: copy_string(element, &names.title),
                minimized: copy_bool(element, &names.minimized).unwrap_or(false),
                subrole: copy_string(element, &names.subrole),
            });
        }
        AxApp {
            pid,
            app_name,
            windows: listed,
        }
    }

    pub(super) fn focus_window(pid: i32, index: usize, title: &str) -> Result<String, AxCallError> {
        ensure_access()?;
        if pid <= 0 {
            return Err(AxCallError::Failed("invalid window target".to_owned()));
        }
        let _ = activate_pid(pid);
        let Some(app) = create_app(pid) else {
            return Err(AxCallError::Failed(
                "couldn't reach that application".to_owned(),
            ));
        };
        let Some(names) = AxNames::new() else {
            return Err(AxCallError::Failed(
                "couldn't prepare Accessibility attributes".to_owned(),
            ));
        };
        set_timeout(app.as_ptr(), 0.2);
        let Some(windows) = copy_array(app.as_ptr(), &names.windows) else {
            return Err(AxCallError::Failed(
                "couldn't find windows for that app".to_owned(),
            ));
        };
        let count = array_len(windows.as_ptr());
        let mut titles = Vec::with_capacity(count);
        for slot in 0..count {
            let element = array_at(windows.as_ptr(), slot);
            if element.is_null() {
                titles.push(String::new());
                continue;
            }
            set_timeout(element, 0.08);
            titles.push(copy_string(element, &names.title));
        }
        let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
        let Some(chosen) = crate::window_switcher::pick_window_index(&refs, index, title) else {
            return Err(AxCallError::Failed(
                "that window is no longer open".to_owned(),
            ));
        };
        let element = array_at(windows.as_ptr(), chosen);
        if element.is_null() {
            return Err(AxCallError::Failed(
                "that window is no longer open".to_owned(),
            ));
        }
        set_timeout(element, 0.2);
        let unminimize = set_bool(element, &names.minimized, false);
        let raised = perform(element, &names.raise);
        let made_main = set_bool(element, &names.main_attr, true);
        let _ = set_bool(element, &names.focused, true);
        for code in [unminimize, raised, made_main] {
            if code == AX_API_DISABLED {
                return Err(AxCallError::Untrusted);
            }
        }
        if unminimize != 0 && raised != 0 && made_main != 0 && raised != AX_ACTION_UNSUPPORTED {
            return Err(map_ax_error(raised, "couldn't focus that window"));
        }
        let shown = titles
            .get(chosen)
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(title.trim());
        if shown.is_empty() {
            Ok("window".to_owned())
        } else {
            Ok(shown.to_owned())
        }
    }

    pub(super) fn collect_menu(pid: i32) -> Result<MenuCollect, AxCallError> {
        ensure_access()?;
        if pid <= 0 {
            return Err(AxCallError::Failed("invalid application".to_owned()));
        }
        let Some(app) = create_app(pid) else {
            return Err(AxCallError::Failed(
                "couldn't reach that application".to_owned(),
            ));
        };
        let Some(names) = AxNames::new() else {
            return Err(AxCallError::Failed(
                "couldn't prepare Accessibility attributes".to_owned(),
            ));
        };
        set_timeout(app.as_ptr(), 0.05);
        let Some(menu_bar) = copy_element(app.as_ptr(), &names.menu_bar) else {
            return Ok(MenuCollect {
                root: UiNode::new("AXMenuBar", ""),
                timed_out: false,
                hit_node_limit: false,
            });
        };
        let mut state = WalkState {
            nodes: 0,
            started: Instant::now(),
            timed_out: false,
            hit_node_limit: false,
        };
        let root = read_node(menu_bar.as_ptr(), &names, 0, &mut state);
        Ok(MenuCollect {
            root,
            timed_out: state.timed_out,
            hit_node_limit: state.hit_node_limit,
        })
    }

    pub(super) fn press_menu_path(pid: i32, path: &[usize]) -> Result<String, AxCallError> {
        ensure_access()?;
        if pid <= 0 || path.is_empty() {
            return Err(AxCallError::Failed("invalid menu path".to_owned()));
        }
        let _ = activate_pid(pid);
        let Some(app) = create_app(pid) else {
            return Err(AxCallError::Failed(
                "couldn't reach that application".to_owned(),
            ));
        };
        let Some(names) = AxNames::new() else {
            return Err(AxCallError::Failed(
                "couldn't prepare Accessibility attributes".to_owned(),
            ));
        };
        set_timeout(app.as_ptr(), 0.08);
        let Some(menu_bar) = copy_element(app.as_ptr(), &names.menu_bar) else {
            return Err(AxCallError::Failed("that app has no menu bar".to_owned()));
        };
        let mut held = vec![menu_bar];
        for index in path {
            let parent = held.last().expect("menu walk keeps a parent").as_ptr();
            set_timeout(parent, 0.05);
            let Some(children) = copy_array(parent, &names.children) else {
                return Err(AxCallError::Failed(
                    "that menu item is no longer available".to_owned(),
                ));
            };
            if *index >= array_len(children.as_ptr()) {
                return Err(AxCallError::Failed(
                    "that menu item is no longer available".to_owned(),
                ));
            }
            let child = array_at(children.as_ptr(), *index);
            let Some(retained) = retain(child) else {
                return Err(AxCallError::Failed(
                    "that menu item is no longer available".to_owned(),
                ));
            };
            held.push(retained);
        }
        let target = held.last().expect("menu path is non-empty").as_ptr();
        set_timeout(target, 0.08);
        let title = copy_string(target, &names.title);
        let pressed = perform(target, &names.press);
        if pressed == AX_API_DISABLED {
            return Err(AxCallError::Untrusted);
        }
        if pressed != 0 {
            return Err(map_ax_error(pressed, "couldn't run that menu command"));
        }
        if title.trim().is_empty() {
            Ok("menu command".to_owned())
        } else {
            Ok(title.trim().to_owned())
        }
    }

    fn read_node(
        element: *mut c_void,
        names: &AxNames,
        depth: usize,
        state: &mut WalkState,
    ) -> UiNode {
        if element.is_null() {
            return UiNode::new("", "");
        }
        if state.nodes >= MENU_MAX_NODES {
            state.hit_node_limit = true;
            return UiNode::new("", "");
        }
        if walk_expired(state.started, MENU_WALK_TIMEOUT, Instant::now()) {
            state.timed_out = true;
            return UiNode::new("", "");
        }
        state.nodes += 1;
        set_timeout(element, 0.05);
        let role = copy_string(element, &names.role);
        let title = copy_string(element, &names.title);
        let subrole = copy_string(element, &names.subrole);
        let enabled = copy_bool(element, &names.enabled).unwrap_or(true);
        let separator = is_separator(&role, &subrole, &title);
        let (cmd_char, cmd_modifiers, cmd_glyph, cmd_virtual_key) = if role == "AXMenuItem" {
            (
                copy_string(element, &names.cmd_char),
                copy_i64(element, &names.cmd_mods).unwrap_or(0),
                copy_i64(element, &names.cmd_glyph).unwrap_or(0),
                copy_i64(element, &names.cmd_virtual).unwrap_or(-1),
            )
        } else {
            (String::new(), 0, 0, -1)
        };
        let mut children = Vec::new();
        let can_descend = !separator
            && enabled
            && depth < MENU_MAX_DEPTH
            && !state.timed_out
            && !state.hit_node_limit;
        if can_descend && let Some(array) = copy_array(element, &names.children) {
            let count = array_len(array.as_ptr()).min(400);
            for index in 0..count {
                if state.nodes >= MENU_MAX_NODES {
                    state.hit_node_limit = true;
                    break;
                }
                if walk_expired(state.started, MENU_WALK_TIMEOUT, Instant::now()) {
                    state.timed_out = true;
                    break;
                }
                children.push(read_node(
                    array_at(array.as_ptr(), index),
                    names,
                    depth + 1,
                    state,
                ));
            }
        }
        UiNode {
            role,
            title,
            enabled,
            separator,
            cmd_char,
            cmd_modifiers,
            cmd_glyph,
            cmd_virtual_key,
            children,
        }
    }

    fn is_separator(role: &str, subrole: &str, title: &str) -> bool {
        let role_lower = role.to_ascii_lowercase();
        let sub_lower = subrole.to_ascii_lowercase();
        role_lower.contains("separator")
            || sub_lower.contains("separator")
            || (role == "AXMenuItem" && title.trim().is_empty())
    }

    fn ensure_access() -> Result<(), AxCallError> {
        if unsafe { AXIsProcessTrusted() } == 0 {
            Err(AxCallError::Untrusted)
        } else {
            Ok(())
        }
    }

    fn map_ax_error(code: i32, fallback: &str) -> AxCallError {
        match code {
            0 => AxCallError::Failed(fallback.to_owned()),
            AX_API_DISABLED => AxCallError::Untrusted,
            AX_INVALID_ELEMENT => {
                AxCallError::Failed("that item is no longer available".to_owned())
            }
            AX_CANNOT_COMPLETE => {
                AxCallError::Failed("the app did not respond to Accessibility".to_owned())
            }
            other => AxCallError::Failed(format!("{fallback} ({other})")),
        }
    }

    struct AutoreleasePool(*mut c_void);

    impl AutoreleasePool {
        fn push() -> Self {
            Self(unsafe { objc_autoreleasePoolPush() })
        }
    }

    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            unsafe { objc_autoreleasePoolPop(self.0) }
        }
    }

    fn activate_pid(pid: i32) -> bool {
        let _pool = AutoreleasePool::push();
        unsafe {
            let class = objc_getClass(c"NSRunningApplication".as_ptr());
            if class.is_null() {
                return false;
            }
            let app = msg_i32(class, sel(c"runningApplicationWithProcessIdentifier:"), pid);
            if app.is_null() {
                return false;
            }
            msg_void(app, sel(c"unhide"));
            // NSApplicationActivateAllWindows | NSApplicationActivateIgnoringOtherApps
            msg_usize(app, sel(c"activateWithOptions:"), 1 | 2);
            true
        }
    }

    fn sel(name: &CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn msg_i32(recv: *mut c_void, selector: *const c_void, arg: i32) -> *mut c_void {
        unsafe {
            let send = std::mem::transmute::<
                *const (),
                unsafe extern "C" fn(*mut c_void, *const c_void, i32) -> *mut c_void,
            >(objc_msgSend as *const ());
            send(recv, selector, arg)
        }
    }

    unsafe fn msg_void(recv: *mut c_void, selector: *const c_void) {
        unsafe {
            let send = std::mem::transmute::<
                *const (),
                unsafe extern "C" fn(*mut c_void, *const c_void),
            >(objc_msgSend as *const ());
            send(recv, selector);
        }
    }

    unsafe fn msg_usize(recv: *mut c_void, selector: *const c_void, arg: usize) {
        unsafe {
            let send = std::mem::transmute::<
                *const (),
                unsafe extern "C" fn(*mut c_void, *const c_void, usize),
            >(objc_msgSend as *const ());
            send(recv, selector, arg);
        }
    }

    fn create_app(pid: i32) -> Option<CfRef> {
        CfRef::from_owned(unsafe { AXUIElementCreateApplication(pid) })
    }

    fn set_timeout(element: *mut c_void, seconds: f32) {
        if element.is_null() {
            return;
        }
        let _ = unsafe { AXUIElementSetMessagingTimeout(element, seconds) };
    }

    fn cfstr(text: &str) -> Option<CfRef> {
        let cstr = CString::new(text).ok()?;
        CfRef::from_owned(unsafe {
            CFStringCreateWithCString(std::ptr::null(), cstr.as_ptr(), CF_STRING_UTF8)
        })
    }

    fn retain(ptr: *mut c_void) -> Option<CfRef> {
        if ptr.is_null() {
            return None;
        }
        CfRef::from_owned(unsafe { CFRetain(ptr.cast()) } as *mut c_void)
    }

    fn copy_value(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
        if element.is_null() {
            return None;
        }
        let mut value: *const c_void = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyAttributeValue(element, attribute.as_ptr().cast(), &mut value)
        };
        if err != 0 {
            return None;
        }
        CfRef::from_owned(value as *mut c_void)
    }

    fn copy_string(element: *mut c_void, attribute: &CfRef) -> String {
        copy_value(element, attribute)
            .as_ref()
            .map(|value| string_from_cf(value.as_ptr()))
            .unwrap_or_default()
    }

    fn copy_bool(element: *mut c_void, attribute: &CfRef) -> Option<bool> {
        let value = copy_value(element, attribute)?;
        bool_from_cf(value.as_ptr())
    }

    fn copy_i64(element: *mut c_void, attribute: &CfRef) -> Option<i64> {
        let value = copy_value(element, attribute)?;
        i64_from_cf(value.as_ptr())
    }

    fn copy_array(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
        let value = copy_value(element, attribute)?;
        if is_type(value.as_ptr(), array_type()) {
            Some(value)
        } else {
            None
        }
    }

    fn copy_element(element: *mut c_void, attribute: &CfRef) -> Option<CfRef> {
        copy_value(element, attribute).filter(|value| !value.as_ptr().is_null())
    }

    fn set_bool(element: *mut c_void, attribute: &CfRef, value: bool) -> i32 {
        let flag = if value {
            unsafe { kCFBooleanTrue }
        } else {
            unsafe { kCFBooleanFalse }
        };
        unsafe { AXUIElementSetAttributeValue(element, attribute.as_ptr().cast(), flag) }
    }

    fn perform(element: *mut c_void, action: &CfRef) -> i32 {
        unsafe { AXUIElementPerformAction(element, action.as_ptr().cast()) }
    }

    fn string_from_cf(value: *mut c_void) -> String {
        if value.is_null() || !is_type(value, string_type()) {
            return String::new();
        }
        unsafe {
            let direct = CFStringGetCStringPtr(value.cast(), CF_STRING_UTF8);
            if !direct.is_null() {
                return CStr::from_ptr(direct).to_string_lossy().into_owned();
            }
            let length = CFStringGetLength(value.cast());
            if length <= 0 || length > 16_384 {
                return String::new();
            }
            let max = CFStringGetMaximumSizeForEncoding(length, CF_STRING_UTF8);
            if max <= 0 || max > 65_536 {
                return String::new();
            }
            let mut buffer = vec![0u8; (max as usize).saturating_add(1)];
            let ok = CFStringGetCString(
                value.cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len() as isize,
                CF_STRING_UTF8,
            );
            if ok == 0 {
                return String::new();
            }
            CStr::from_ptr(buffer.as_ptr().cast())
                .to_string_lossy()
                .into_owned()
        }
    }

    fn bool_from_cf(value: *mut c_void) -> Option<bool> {
        if value.is_null() {
            return None;
        }
        if is_type(value, bool_type()) {
            return Some(unsafe { CFBooleanGetValue(value.cast()) } != 0);
        }
        i64_from_cf(value).map(|number| number != 0)
    }

    fn i64_from_cf(value: *mut c_void) -> Option<i64> {
        if value.is_null() || !is_type(value, number_type()) {
            return None;
        }
        let mut wide = 0i64;
        if unsafe {
            CFNumberGetValue(
                value.cast(),
                CF_NUMBER_SINT64,
                (&mut wide as *mut i64).cast(),
            )
        } != 0
        {
            return Some(wide);
        }
        let mut narrow = 0i32;
        if unsafe {
            CFNumberGetValue(
                value.cast(),
                CF_NUMBER_SINT32,
                (&mut narrow as *mut i32).cast(),
            )
        } != 0
        {
            return Some(i64::from(narrow));
        }
        None
    }

    fn f64_from_cf(value: *const c_void) -> Option<f64> {
        if value.is_null() || !is_type(value as *mut c_void, number_type()) {
            return None;
        }
        let mut wide = 0f64;
        if unsafe { CFNumberGetValue(value, CF_NUMBER_FLOAT64, (&mut wide as *mut f64).cast()) }
            != 0
        {
            return Some(wide);
        }
        let mut narrow = 0f32;
        if unsafe { CFNumberGetValue(value, CF_NUMBER_FLOAT32, (&mut narrow as *mut f32).cast()) }
            != 0
        {
            return Some(f64::from(narrow));
        }
        None
    }

    fn dict_string(dict: *const c_void, key: *const c_void) -> String {
        string_from_cf(dict_get(dict, key) as *mut c_void)
    }

    fn dict_i32(dict: *const c_void, key: *const c_void) -> Option<i32> {
        let number = i64_from_cf(dict_get(dict, key) as *mut c_void)?;
        i32::try_from(number).ok()
    }

    fn dict_bool(dict: *const c_void, key: *const c_void) -> Option<bool> {
        bool_from_cf(dict_get(dict, key) as *mut c_void)
    }

    fn dict_f64(dict: *const c_void, key: *const c_void) -> Option<f64> {
        f64_from_cf(dict_get(dict, key))
    }

    fn dict_get(dict: *const c_void, key: *const c_void) -> *const c_void {
        if dict.is_null() || key.is_null() {
            return std::ptr::null();
        }
        unsafe { CFDictionaryGetValue(dict, key) }
    }

    fn array_len(array: *mut c_void) -> usize {
        if array.is_null() {
            return 0;
        }
        let count = unsafe { CFArrayGetCount(array.cast()) };
        if count <= 0 { 0 } else { count as usize }
    }

    fn array_at(array: *mut c_void, index: usize) -> *mut c_void {
        if array.is_null() {
            return std::ptr::null_mut();
        }
        unsafe { CFArrayGetValueAtIndex(array.cast(), index as isize) as *mut c_void }
    }

    fn is_type(value: *mut c_void, type_id: usize) -> bool {
        !value.is_null() && unsafe { CFGetTypeID(value.cast()) } == type_id
    }

    fn string_type() -> usize {
        unsafe { CFStringGetTypeID() }
    }

    fn array_type() -> usize {
        unsafe { CFArrayGetTypeID() }
    }

    fn dict_type() -> usize {
        unsafe { CFDictionaryGetTypeID() }
    }

    fn number_type() -> usize {
        unsafe { CFNumberGetTypeID() }
    }

    fn bool_type() -> usize {
        unsafe { CFBooleanGetTypeID() }
    }

    fn cg_owner_pid() -> *const c_void {
        unsafe { kCGWindowOwnerPID }
    }

    fn cg_owner_name() -> *const c_void {
        unsafe { kCGWindowOwnerName }
    }

    fn cg_window_name() -> *const c_void {
        unsafe { kCGWindowName }
    }

    fn cg_window_layer() -> *const c_void {
        unsafe { kCGWindowLayer }
    }

    fn cg_window_onscreen() -> *const c_void {
        unsafe { kCGWindowIsOnscreen }
    }

    fn cg_window_alpha() -> *const c_void {
        unsafe { kCGWindowAlpha }
    }
}
