//! Hide Spark when its primary panel loses OS focus, without quitting the process.
//!
//! Draki v0.2.3 emits `SystemEvent::WindowFocused`, `SystemEvent::WindowBlurred`,
//! and `SystemEvent::PreviewClosed` from GPUI's native window and Quick Look
//! observers. `src/main.rs` forwards those events here so focus auto-hide and
//! Quick Look suppression stay cross-platform with no custom AppKit observers.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::runtime_bridge;

/// Ignore blur briefly after a summon. Desktop window managers can deliver a
/// transitional resign while the panel is being ordered front and made key.
const SUMMON_FOCUS_GUARD: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusDecision {
    Ignore,
    Hide,
}

#[derive(Debug)]
pub struct FocusHideController {
    enabled: bool,
    /// True after the panel has actually been key since the last hide.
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
    /// that is already key may not receive another focus event, and must
    /// still hide on a later real blur once the guard expires.
    pub fn note_summon(&mut self, at: Instant) {
        self.hidden = false;
        self.guard_until = at.checked_add(SUMMON_FOCUS_GUARD);
    }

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
    CONTROLLER.lock().unwrap_or_else(|err| err.into_inner())
}

pub fn set_auto_hide_enabled(enabled: bool) {
    controller().set_enabled(enabled);
}

pub fn note_launcher_shown() {
    controller().note_summon(Instant::now());
}

fn auto_hide_deadline() -> std::sync::MutexGuard<'static, Option<Instant>> {
    static DEADLINE: Mutex<Option<Instant>> = Mutex::new(None);
    DEADLINE.lock().unwrap_or_else(|err| err.into_inner())
}

/// Ignore blur until `duration` elapses. Dock and Finder restarts resign key
/// without the user leaving Spark; the panel must stay up across that gap.
pub fn suppress_auto_hide_for(duration: Duration) {
    suppress_auto_hide_at(Instant::now(), duration);
}

pub(crate) fn suppress_auto_hide_at(at: Instant, duration: Duration) {
    let Some(until) = at.checked_add(duration) else {
        return;
    };
    let mut deadline = auto_hide_deadline();
    let next = match *deadline {
        Some(existing) if existing > until => existing,
        _ => until,
    };
    *deadline = Some(next);
}

fn auto_hide_suppressed(at: Instant) -> bool {
    auto_hide_deadline().is_some_and(|until| at < until)
}

#[cfg(test)]
fn set_auto_hide_deadline_for_test(deadline: Option<Instant>) {
    *auto_hide_deadline() = deadline;
}

static QUICK_LOOK_OPEN: AtomicBool = AtomicBool::new(false);
static SUPPRESS_QUICK_LOOK_REFOCUS: AtomicBool = AtomicBool::new(false);

/// Records that Quick Look took focus so the resulting panel blur does not hide Spark.
pub fn note_quick_look_opened() {
    SUPPRESS_QUICK_LOOK_REFOCUS.store(false, Ordering::SeqCst);
    QUICK_LOOK_OPEN.store(true, Ordering::SeqCst);
}

/// Handles `SystemEvent::WindowFocused` / `SystemEvent::WindowBlurred` for the primary window.
pub fn on_window_activation(focused: bool) {
    on_window_activation_at(focused, Instant::now());
}

pub(crate) fn on_window_activation_at(focused: bool, at: Instant) {
    if !focused && QUICK_LOOK_OPEN.load(Ordering::SeqCst) {
        return;
    }
    if !focused && auto_hide_suppressed(at) {
        return;
    }
    let decision = controller().on_activation(focused, at);
    if decision == FocusDecision::Hide {
        runtime_bridge::hide_launcher();
    }
}

/// Handles `SystemEvent::PreviewClosed`: clears Quick Look tracking and refocuses Spark
/// unless Spark itself dismissed the preview while hiding.
pub fn on_preview_closed() {
    QUICK_LOOK_OPEN.store(false, Ordering::SeqCst);
    if SUPPRESS_QUICK_LOOK_REFOCUS.swap(false, Ordering::SeqCst) {
        return;
    }
    if runtime_bridge::launcher_is_visible() {
        runtime_bridge::show_launcher();
    }
}

/// Dismisses an active native Quick Look panel before Spark hides, so it cannot float alone.
pub fn dismiss_quick_look_panel() {
    if !QUICK_LOOK_OPEN.swap(false, Ordering::SeqCst) {
        return;
    }
    SUPPRESS_QUICK_LOOK_REFOCUS.store(true, Ordering::SeqCst);
    if let Some(handle) = runtime_bridge::current_app_handle() {
        let _ = handle.dismiss_preview_file(draki_runtime::PRIMARY_WINDOW_LABEL);
    }
}

mod frontmost;
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod paste;
mod subproc;
#[cfg(any(target_os = "windows", test))]
mod windows;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_platforms;

#[allow(unused_imports)]
pub use frontmost::{
    FrontmostApp, external_frontmost, external_frontmost_app, frontmost_app_identity,
    frontmost_app_info, is_finder_frontmost,
};
#[cfg(any(target_os = "windows", target_os = "linux"))]
pub use paste::{restore_previous_focus, synthesize_paste_keystroke};
