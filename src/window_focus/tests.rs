use super::*;

struct WindowFocusTestGuard {
    _launcher: std::sync::MutexGuard<'static, ()>,
    launcher_visible: bool,
    enabled: bool,
    latched: bool,
    hidden: bool,
    guard_until: Option<Instant>,
    quick_look: bool,
    suppress_refocus: bool,
    deadline: Option<Instant>,
}

impl WindowFocusTestGuard {
    fn acquire() -> Self {
        let launcher = runtime_bridge::launcher_test_guard();
        let launcher_visible = runtime_bridge::launcher_is_visible();
        let (enabled, latched, hidden, guard_until) = {
            let focus = super::controller();
            (
                focus.enabled,
                focus.latched,
                focus.hidden,
                focus.guard_until,
            )
        };
        Self {
            _launcher: launcher,
            launcher_visible,
            enabled,
            latched,
            hidden,
            guard_until,
            quick_look: super::QUICK_LOOK_OPEN.load(Ordering::SeqCst),
            suppress_refocus: super::SUPPRESS_QUICK_LOOK_REFOCUS.load(Ordering::SeqCst),
            deadline: *super::auto_hide_deadline(),
        }
    }
}

impl Drop for WindowFocusTestGuard {
    fn drop(&mut self) {
        if self.launcher_visible {
            runtime_bridge::show_launcher();
        } else {
            runtime_bridge::hide_launcher();
        }
        {
            let mut focus = super::controller();
            focus.enabled = self.enabled;
            focus.latched = self.latched;
            focus.hidden = self.hidden;
            focus.guard_until = self.guard_until;
        }
        super::QUICK_LOOK_OPEN.store(self.quick_look, Ordering::SeqCst);
        super::SUPPRESS_QUICK_LOOK_REFOCUS.store(self.suppress_refocus, Ordering::SeqCst);
        super::set_auto_hide_deadline_for_test(self.deadline);
    }
}

struct Launcher {
    focus: FocusHideController,
    visible: bool,
    hides: u32,
}

impl Launcher {
    fn new(enabled: bool) -> Self {
        Self {
            focus: FocusHideController::new(enabled),
            visible: true,
            hides: 0,
        }
    }

    fn summon(&mut self, at: Instant) {
        self.visible = true;
        self.focus.note_summon(at);
    }

    fn activation(&mut self, focused: bool, at: Instant) -> FocusDecision {
        let decision = self.focus.on_activation(focused, at);
        if decision == FocusDecision::Hide {
            self.visible = false;
            self.hides += 1;
        }
        decision
    }
}

fn ms(base: Instant, millis: u64) -> Instant {
    base + Duration::from_millis(millis)
}

#[test]
fn summon_guard_is_inside_the_requested_window() {
    assert!(SUMMON_FOCUS_GUARD >= Duration::from_millis(250));
    assert!(SUMMON_FOCUS_GUARD <= Duration::from_millis(350));
}

#[test]
fn initial_inactive_blur_does_not_hide() {
    let base = Instant::now();
    let mut launcher = Launcher::new(true);

    assert_eq!(launcher.activation(false, base), FocusDecision::Ignore);
    assert_eq!(
        launcher.activation(false, ms(base, 5_000)),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);
    assert_eq!(launcher.hides, 0);
}

#[test]
fn blur_after_focus_hides_when_no_summon_guard_is_active() {
    let base = Instant::now();
    let mut launcher = Launcher::new(true);

    assert_eq!(launcher.activation(true, base), FocusDecision::Ignore);
    assert!(launcher.visible);
    assert_eq!(launcher.activation(false, ms(base, 1)), FocusDecision::Hide);
    assert!(!launcher.visible);
}

#[test]
fn summon_guard_ignores_transitional_blur_including_a_brief_focus() {
    let base = Instant::now();
    let mut launcher = Launcher::new(true);
    launcher.activation(true, base);
    launcher.activation(false, ms(base, 1));
    assert!(!launcher.visible);

    let summon_at = ms(base, 50);
    launcher.summon(summon_at);
    assert!(launcher.visible);
    assert_eq!(
        launcher.activation(true, ms(summon_at, 10)),
        FocusDecision::Ignore
    );
    assert_eq!(
        launcher.activation(
            false,
            summon_at + SUMMON_FOCUS_GUARD - Duration::from_millis(1)
        ),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);
    assert_eq!(launcher.hides, 1);
}

#[test]
fn blur_after_the_summon_guard_hides() {
    let base = Instant::now();
    let mut launcher = Launcher::new(true);

    launcher.summon(base);
    launcher.activation(true, ms(base, 20));
    assert_eq!(
        launcher.activation(false, base + SUMMON_FOCUS_GUARD - Duration::from_millis(1)),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);

    assert_eq!(
        launcher.activation(false, base + SUMMON_FOCUS_GUARD),
        FocusDecision::Hide
    );
    assert!(!launcher.visible);
}

#[test]
fn disabled_test_mode_never_hides() {
    let base = Instant::now();
    let mut launcher = Launcher::new(false);

    launcher.activation(true, base);
    assert_eq!(
        launcher.activation(false, ms(base, 1_000)),
        FocusDecision::Ignore
    );
    launcher.summon(ms(base, 1_100));
    launcher.activation(true, ms(base, 1_120));
    assert_eq!(
        launcher.activation(false, ms(base, 2_000)),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);
    assert_eq!(launcher.hides, 0);
}

#[test]
fn hide_then_summon_restores_and_a_later_blur_hides_again() {
    let base = Instant::now();
    let mut launcher = Launcher::new(true);

    launcher.summon(base);
    launcher.activation(true, ms(base, 10));
    launcher.activation(
        false,
        base + SUMMON_FOCUS_GUARD + Duration::from_millis(100),
    );
    assert!(!launcher.visible);

    let second_summon = base + SUMMON_FOCUS_GUARD + Duration::from_millis(200);
    launcher.summon(second_summon);
    assert!(launcher.visible);
    assert_eq!(
        launcher.activation(
            false,
            second_summon + SUMMON_FOCUS_GUARD - Duration::from_millis(100)
        ),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);

    launcher.activation(
        true,
        second_summon + SUMMON_FOCUS_GUARD - Duration::from_millis(40),
    );
    assert_eq!(
        launcher.activation(false, second_summon + SUMMON_FOCUS_GUARD),
        FocusDecision::Hide
    );
    assert!(!launcher.visible);
    assert_eq!(
        launcher.activation(
            false,
            second_summon + SUMMON_FOCUS_GUARD + Duration::from_millis(100)
        ),
        FocusDecision::Ignore
    );
    assert_eq!(launcher.hides, 2);
}

#[test]
fn suppress_auto_hide_ignores_blur_until_deadline_and_never_shortens_existing_window() {
    let _guard = WindowFocusTestGuard::acquire();
    super::set_auto_hide_enabled(true);
    super::set_auto_hide_deadline_for_test(None);
    super::QUICK_LOOK_OPEN.store(false, Ordering::SeqCst);
    runtime_bridge::show_launcher();
    let t0 = Instant::now();
    super::on_window_activation_at(true, t0);

    let after_guard = t0 + SUMMON_FOCUS_GUARD;
    super::suppress_auto_hide_at(after_guard, Duration::from_secs(2));
    // A shorter suppression must not shrink an already longer deadline.
    super::suppress_auto_hide_at(after_guard, Duration::from_millis(100));

    super::on_window_activation_at(false, after_guard + Duration::from_secs(1));
    assert!(runtime_bridge::launcher_is_visible());

    super::on_window_activation_at(
        false,
        after_guard + Duration::from_secs(2) - Duration::from_millis(1),
    );
    assert!(runtime_bridge::launcher_is_visible());

    super::on_window_activation_at(false, after_guard + Duration::from_secs(2));
    assert!(!runtime_bridge::launcher_is_visible());
}

#[test]
fn quick_look_open_suppresses_blur_and_preview_closed_restores_focus() {
    let _guard = WindowFocusTestGuard::acquire();
    super::set_auto_hide_enabled(true);
    super::set_auto_hide_deadline_for_test(None);
    runtime_bridge::show_launcher();
    let t0 = Instant::now();
    super::on_window_activation_at(true, t0);

    super::note_quick_look_opened();
    assert!(super::QUICK_LOOK_OPEN.load(Ordering::SeqCst));
    super::on_window_activation_at(false, t0 + SUMMON_FOCUS_GUARD);
    assert!(runtime_bridge::launcher_is_visible());

    super::on_preview_closed();
    assert!(!super::QUICK_LOOK_OPEN.load(Ordering::SeqCst));
    assert!(runtime_bridge::launcher_is_visible());

    // Refocus re-armed the post-summon guard, so a blur before the guard expires is ignored.
    super::on_window_activation_at(false, t0);
    assert!(runtime_bridge::launcher_is_visible());

    // Once the re-armed guard expires, a real blur hides the launcher again.
    let after_rearm = Instant::now() + SUMMON_FOCUS_GUARD;
    super::on_window_activation_at(false, after_rearm);
    assert!(!runtime_bridge::launcher_is_visible());
}

#[test]
fn dismissing_quick_look_during_hide_does_not_refocus_when_preview_closed_arrives() {
    let _guard = WindowFocusTestGuard::acquire();
    super::set_auto_hide_enabled(true);
    super::set_auto_hide_deadline_for_test(None);
    runtime_bridge::show_launcher();
    super::on_window_activation_at(true, Instant::now());

    super::note_quick_look_opened();
    runtime_bridge::hide_launcher();
    assert!(!runtime_bridge::launcher_is_visible());
    assert!(!super::QUICK_LOOK_OPEN.load(Ordering::SeqCst));
    assert!(super::SUPPRESS_QUICK_LOOK_REFOCUS.load(Ordering::SeqCst));

    super::on_preview_closed();
    assert!(!runtime_bridge::launcher_is_visible());
    assert!(!super::SUPPRESS_QUICK_LOOK_REFOCUS.load(Ordering::SeqCst));
}

#[test]
fn preview_closed_does_not_show_an_already_hidden_launcher() {
    let _guard = WindowFocusTestGuard::acquire();
    super::QUICK_LOOK_OPEN.store(false, Ordering::SeqCst);
    super::SUPPRESS_QUICK_LOOK_REFOCUS.store(false, Ordering::SeqCst);
    runtime_bridge::hide_launcher();
    assert!(!runtime_bridge::launcher_is_visible());

    super::on_preview_closed();
    assert!(!runtime_bridge::launcher_is_visible());
}

#[test]
fn toggle_launcher_flips_visibility_between_shown_and_hidden() {
    let _guard = WindowFocusTestGuard::acquire();

    runtime_bridge::show_launcher();
    assert!(runtime_bridge::launcher_is_visible());

    runtime_bridge::toggle_launcher();
    assert!(!runtime_bridge::launcher_is_visible());

    runtime_bridge::toggle_launcher();
    assert!(runtime_bridge::launcher_is_visible());
    runtime_bridge::discard_pending_summon();
}

#[test]
fn frontmost_app_identity_filters_sparks_own_pid() {
    let spark = FrontmostApp {
        pid: 42,
        bundle_id: Some("dev.draki.spark".to_string()),
        name: Some("Spark".to_string()),
    };
    assert!(external_frontmost(Some(spark), 42).is_none());

    let finder = FrontmostApp {
        pid: 99,
        bundle_id: Some("com.apple.finder".to_string()),
        name: Some("Finder".to_string()),
    };
    let kept = external_frontmost(Some(finder), 42).expect("other app");
    assert_eq!(kept.pid, 99);
    assert_eq!(kept.bundle_id.as_deref(), Some("com.apple.finder"));
    assert_eq!(kept.name.as_deref(), Some("Finder"));
    assert!(external_frontmost(None, 42).is_none());
}

#[test]
fn finder_frontmost_matches_bundle_id_and_falls_back_to_the_name() {
    assert!(super::is_finder_frontmost(Some("com.apple.finder"), None));
    assert!(super::is_finder_frontmost(
        Some("com.apple.finder"),
        Some("Something Else")
    ));
    assert!(super::is_finder_frontmost(None, Some("Finder")));
    assert!(super::is_finder_frontmost(Some(""), Some("Finder")));
    assert!(!super::is_finder_frontmost(
        Some("com.apple.Safari"),
        Some("Finder")
    ));
    assert!(!super::is_finder_frontmost(
        Some("com.apple.Safari"),
        Some("Safari")
    ));
    assert!(!super::is_finder_frontmost(None, Some("finder")));
    assert!(!super::is_finder_frontmost(None, None));
}
