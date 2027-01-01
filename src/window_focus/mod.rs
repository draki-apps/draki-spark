//! Hide Spark when its panel loses OS focus, without quitting the process.
//!
//! `draki-gpui-core` listens to GPUI activation, but `boot.rs` only dispatches
//! `SystemEvent::WindowFocused { window_id }` when `window.is_window_active()`
//! is already true. The event has no `focused` flag, so a blur never reaches
//! plugins or `on_event`. GPUI's own macOS backend updates that flag from
//! `windowDidBecomeKey` / `windowDidResignKey` (`on_active_status_change`).
//! Spark subscribes to those same notifications from `on_window_ready`, which
//! survives codegen. The primary window's GPUI activation observer also calls
//! [`on_window_activation`] when that generated hook is present; both paths
//! share this state machine and a second blur is a no-op.
//!
//! In-window GPUI modals (Settings, Onboarding) do not resign the OS key
//! window, so they do not hide the panel.
//!
//! On macOS, the primary panel is also removed from the Dock, `Cmd+Tab`,
//! Mission Control, and window cycling after GPUI finishes launching. That
//! runs from [`watch_window`], which is too late for GPUI to put the app back
//! on `NSApplicationActivationPolicyRegular`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::runtime_bridge;

/// Ignore blur briefly after a summon. macOS can deliver a transitional
/// resign while the panel is being ordered front and made key.
const SUMMON_FOCUS_GUARD: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub enum FocusDecision {
    Ignore,
    Hide,
}

#[derive(Debug)]
pub struct FocusHideController {
    enabled: bool,
    /// True after the panel has actually been key since the last hide.
    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    latched: bool,
    hidden: bool,
    guard_until: Option<Instant>,
}

impl FocusHideController {
    pub const fn new(enabled: bool) -> Self {
        Self {
            enabled,
            latched: false,
            hidden: false,
            guard_until: None,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Arm the post-summon guard. Does not clear [`Self::latched`]: a panel
    /// that is already key may not receive another become-key event, and must
    /// still hide on a later real blur once the guard expires.
    pub fn note_summon(&mut self, at: Instant) {
        self.hidden = false;
        self.guard_until = Some(at + SUMMON_FOCUS_GUARD);
    }

    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    pub fn on_activation(&mut self, focused: bool, at: Instant) -> FocusDecision {
        if !self.enabled {
            return FocusDecision::Ignore;
        }
        if focused {
            self.latched = true;
            self.hidden = false;
            return FocusDecision::Ignore;
        }
        if self.hidden || !self.latched {
            return FocusDecision::Ignore;
        }
        if self.guard_until.is_some_and(|until| at < until) {
            return FocusDecision::Ignore;
        }
        self.hidden = true;
        FocusDecision::Hide
    }
}

fn controller() -> std::sync::MutexGuard<'static, FocusHideController> {
    static CONTROLLER: Mutex<FocusHideController> = Mutex::new(FocusHideController::new(true));
    CONTROLLER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set_auto_hide_enabled(enabled: bool) {
    controller().set_enabled(enabled);
}

/// `NSWindowCollectionBehavior` (`NSUInteger`).
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const CAN_JOIN_ALL_SPACES: usize = 1 << 0;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const MOVE_TO_ACTIVE_SPACE: usize = 1 << 1;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const MANAGED: usize = 1 << 2;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const TRANSIENT: usize = 1 << 3;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const STATIONARY: usize = 1 << 4;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const PARTICIPATES_IN_CYCLE: usize = 1 << 5;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const IGNORES_CYCLE: usize = 1 << 6;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_PRIMARY: usize = 1 << 7;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const FULL_SCREEN_NONE: usize = 1 << 9;

/// Pairs AppKit treats as mutually exclusive. Leaving any of these set next to
/// the switcher-exclusion bits makes `setCollectionBehavior:` raise
/// `NSInvalidArgumentException`.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const CONFLICTING_COLLECTION_BEHAVIOR: usize = MOVE_TO_ACTIVE_SPACE
    | MANAGED
    | STATIONARY
    | PARTICIPATES_IN_CYCLE
    | FULL_SCREEN_PRIMARY
    | FULL_SCREEN_NONE;

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const SWITCHER_EXCLUDED_COLLECTION_BEHAVIOR: usize =
    CAN_JOIN_ALL_SPACES | TRANSIENT | IGNORES_CYCLE | FULL_SCREEN_AUXILIARY;

fn switcher_exclusion() -> std::sync::MutexGuard<'static, bool> {
    static ENABLED: Mutex<bool> = Mutex::new(true);
    ENABLED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Drop the primary panel from the Dock, Cmd+Tab, Mission Control, and
/// Cmd+` / AltTab cycling. Disabled for headless and devtools launches.
pub fn set_exclude_from_switcher(enabled: bool) {
    *switcher_exclusion() = enabled;
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn exclude_from_switcher_enabled() -> bool {
    *switcher_exclusion()
}

/// Keep join-all-spaces and fullscreen-auxiliary, add transient + ignores-cycle,
/// and clear the mutually exclusive bits those flags conflict with.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn collection_behavior_excluding_switcher(current: usize) -> usize {
    (current & !CONFLICTING_COLLECTION_BEHAVIOR) | SWITCHER_EXCLUDED_COLLECTION_BEHAVIOR
}

pub fn note_launcher_shown() {
    controller().note_summon(Instant::now());
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
pub fn on_window_activation(focused: bool) {
    on_window_activation_with_key_class(focused, current_key_window_class());
}

fn auto_hide_deadline() -> std::sync::MutexGuard<'static, Option<Instant>> {
    static DEADLINE: Mutex<Option<Instant>> = Mutex::new(None);
    DEADLINE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ignore blur until `duration` elapses. Dock and Finder restarts resign key
/// without the user leaving Spark; the panel must stay up across that gap.
pub fn suppress_auto_hide_for(duration: Duration) {
    let until = Instant::now() + duration;
    let mut deadline = auto_hide_deadline();
    let next = match *deadline {
        Some(existing) if existing > until => existing,
        _ => until,
    };
    *deadline = Some(next);
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn auto_hide_suppressed(at: Instant) -> bool {
    auto_hide_deadline().is_some_and(|until| at < until)
}

#[cfg(test)]
fn set_auto_hide_deadline_for_test(deadline: Option<Instant>) {
    *auto_hide_deadline() = deadline;
}

#[cfg(test)]
fn prepare_latched_window_for_test() {
    let mut focus = controller();
    focus.enabled = true;
    focus.latched = true;
    focus.hidden = false;
    focus.guard_until = Some(Instant::now() - Duration::from_millis(5));
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn on_window_activation_with_key_class(focused: bool, key_class: Option<String>) {
    if !focused && blur_while_quick_look(key_class.as_deref()) {
        note_quick_look_opened();
        return;
    }
    if !focused && auto_hide_suppressed(Instant::now()) {
        return;
    }
    let decision = controller().on_activation(focused, Instant::now());
    if decision == FocusDecision::Hide {
        runtime_bridge::hide_launcher();
    }
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn current_key_window_class() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        macos::key_window_class()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn blur_while_quick_look(key_class: Option<&str>) -> bool {
    key_class.is_some_and(is_quick_look_panel_class)
}

fn is_quick_look_panel_class(name: &str) -> bool {
    name.contains("QLPreviewPanel")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
enum QuickLookCloseAction {
    Refocus,
    Hide,
    Ignore,
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn quick_look_close_action(
    suppress_refocus: bool,
    app_active: bool,
    key_class: Option<&str>,
    spark_is_key: bool,
) -> QuickLookCloseAction {
    if suppress_refocus || spark_is_key {
        return QuickLookCloseAction::Ignore;
    }
    if !app_active {
        return QuickLookCloseAction::Hide;
    }
    if key_class.is_none() || key_class.is_some_and(is_quick_look_panel_class) {
        return QuickLookCloseAction::Refocus;
    }
    QuickLookCloseAction::Hide
}

static QUICK_LOOK_OPEN: AtomicBool = AtomicBool::new(false);
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
static SUPPRESS_QUICK_LOOK_REFOCUS: AtomicBool = AtomicBool::new(false);

/// Records that Quick Look took the key window so a resign is not treated as a blur.
pub fn note_quick_look_opened() {
    QUICK_LOOK_OPEN.store(true, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn note_quick_look_closed() {
    QUICK_LOOK_OPEN.store(false, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn suppress_quick_look_refocus() {
    SUPPRESS_QUICK_LOOK_REFOCUS.store(true, Ordering::SeqCst);
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn take_quick_look_suppress() -> bool {
    SUPPRESS_QUICK_LOOK_REFOCUS.swap(false, Ordering::SeqCst)
}

/// Closes a visible shared Quick Look panel before Spark hides, so it cannot float alone.
pub fn dismiss_quick_look_panel() {
    #[cfg(target_os = "macos")]
    macos::close_visible_quick_look();
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn handle_quick_look_panel_closed() {
    #[cfg(target_os = "macos")]
    {
        static CLOSING: AtomicBool = AtomicBool::new(false);
        if CLOSING.swap(true, Ordering::SeqCst) {
            let _ = take_quick_look_suppress();
            return;
        }
        let (app_active, key_class, spark_is_key) = macos::quick_look_close_context();
        let action = quick_look_close_action(
            take_quick_look_suppress(),
            app_active,
            key_class.as_deref(),
            spark_is_key,
        );
        note_quick_look_closed();
        match action {
            QuickLookCloseAction::Ignore => {}
            QuickLookCloseAction::Refocus => macos::refocus_spark_window(),
            QuickLookCloseAction::Hide => on_window_activation_with_key_class(false, None),
        }
        CLOSING.store(false, Ordering::SeqCst);
    }
}

mod frontmost;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(test)]
mod tests;

#[allow(unused_imports)]
pub use frontmost::{
    FrontmostApp, external_frontmost, external_frontmost_app, frontmost_app_identity,
    frontmost_app_info, is_finder_frontmost, watch_window,
};
