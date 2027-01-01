use super::*;

struct WindowFocusTestGuard {
    _launcher: std::sync::MutexGuard<'static, ()>,
    exclude: bool,
    enabled: bool,
    latched: bool,
    hidden: bool,
    guard_until: Option<Instant>,
    quick_look: bool,
    deadline: Option<Instant>,
}

impl WindowFocusTestGuard {
    fn acquire() -> Self {
        let launcher = runtime_bridge::launcher_test_guard();
        let focus = super::controller();
        let enabled = focus.enabled;
        let latched = focus.latched;
        let hidden = focus.hidden;
        let guard_until = focus.guard_until;
        drop(focus);
        Self {
            _launcher: launcher,
            exclude: super::exclude_from_switcher_enabled(),
            enabled,
            latched,
            hidden,
            guard_until,
            quick_look: super::QUICK_LOOK_OPEN.load(std::sync::atomic::Ordering::SeqCst),
            deadline: *super::auto_hide_deadline(),
        }
    }
}

impl Drop for WindowFocusTestGuard {
    fn drop(&mut self) {
        super::set_exclude_from_switcher(self.exclude);
        {
            let mut focus = super::controller();
            focus.enabled = self.enabled;
            focus.latched = self.latched;
            focus.hidden = self.hidden;
            focus.guard_until = self.guard_until;
        }
        super::QUICK_LOOK_OPEN.store(self.quick_look, std::sync::atomic::Ordering::SeqCst);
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

    launcher.summon(ms(base, 50));
    assert!(launcher.visible);
    assert_eq!(
        launcher.activation(true, ms(base, 60)),
        FocusDecision::Ignore
    );
    assert_eq!(
        launcher.activation(false, ms(base, 50 + 299)),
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
        launcher.activation(false, ms(base, 299)),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);

    assert_eq!(
        launcher.activation(false, ms(base, 300)),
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
    launcher.activation(false, ms(base, 400));
    assert!(!launcher.visible);

    launcher.summon(ms(base, 500));
    assert!(launcher.visible);
    assert_eq!(
        launcher.activation(false, ms(base, 700)),
        FocusDecision::Ignore
    );
    assert!(launcher.visible);

    launcher.activation(true, ms(base, 760));
    assert_eq!(
        launcher.activation(false, ms(base, 500 + 300)),
        FocusDecision::Hide
    );
    assert!(!launcher.visible);
    assert_eq!(
        launcher.activation(false, ms(base, 900)),
        FocusDecision::Ignore
    );
    assert_eq!(launcher.hides, 2);
}

#[test]
fn headless_primary_window_does_not_install_a_monitor() {
    let window = draki_runtime::WindowHandleRef::headless("main");
    super::watch_window(&window);
}

#[test]
fn collection_behavior_excludes_switchers_and_clears_conflicts() {
    let polluted = super::MANAGED
        | super::STATIONARY
        | super::PARTICIPATES_IN_CYCLE
        | super::MOVE_TO_ACTIVE_SPACE
        | super::FULL_SCREEN_PRIMARY
        | super::FULL_SCREEN_NONE
        | (1usize << 11);
    let behavior = super::collection_behavior_excluding_switcher(polluted);
    let required = super::CAN_JOIN_ALL_SPACES
        | super::TRANSIENT
        | super::IGNORES_CYCLE
        | super::FULL_SCREEN_AUXILIARY;
    assert_eq!(behavior & required, required);
    assert_eq!(
        behavior & (super::MANAGED | super::STATIONARY | super::PARTICIPATES_IN_CYCLE),
        0
    );
    assert_eq!(behavior & super::MOVE_TO_ACTIVE_SPACE, 0);
    assert_eq!(
        behavior & (super::FULL_SCREEN_PRIMARY | super::FULL_SCREEN_NONE),
        0
    );
    assert_ne!(behavior & (1usize << 11), 0);

    assert_eq!(
        super::collection_behavior_excluding_switcher(required),
        required
    );
}

#[test]
fn exclude_from_switcher_toggle_is_safe_for_headless_windows() {
    let _guard = WindowFocusTestGuard::acquire();
    let primary = draki_runtime::WindowHandleRef::headless("main");
    let other = draki_runtime::WindowHandleRef::headless("settings");

    super::set_exclude_from_switcher(false);
    assert!(!super::exclude_from_switcher_enabled());
    super::watch_window(&primary);
    super::watch_window(&other);

    super::set_exclude_from_switcher(true);
    assert!(super::exclude_from_switcher_enabled());
    super::watch_window(&primary);
    super::watch_window(&other);
}

#[test]
fn suppress_auto_hide_for_ignores_blur_until_the_deadline() {
    let _guard = WindowFocusTestGuard::acquire();
    super::set_auto_hide_enabled(true);
    super::set_auto_hide_deadline_for_test(None);
    runtime_bridge::show_launcher();
    super::prepare_latched_window_for_test();
    super::suppress_auto_hide_for(Duration::from_secs(2));
    super::on_window_activation(false);
    assert!(runtime_bridge::launcher_is_visible());

    super::set_auto_hide_deadline_for_test(Some(Instant::now() - Duration::from_millis(1)));
    super::prepare_latched_window_for_test();
    super::set_auto_hide_deadline_for_test(Some(Instant::now() - Duration::from_millis(1)));
    super::on_window_activation(false);
    assert!(!runtime_bridge::launcher_is_visible());
    super::set_auto_hide_deadline_for_test(None);
}

#[test]
fn hide_launcher_clears_visible_flag_so_the_next_toggle_shows() {
    let _guard = runtime_bridge::launcher_test_guard();

    runtime_bridge::show_launcher();
    assert!(runtime_bridge::launcher_is_visible());

    runtime_bridge::hide_launcher();
    assert!(!runtime_bridge::launcher_is_visible());

    if runtime_bridge::launcher_is_visible() {
        runtime_bridge::hide_launcher();
    } else {
        runtime_bridge::show_launcher();
    }
    assert!(runtime_bridge::launcher_is_visible());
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
    let _ = frontmost_app_identity();
    let _ = external_frontmost_app();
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

#[test]
fn quick_look_key_window_ignores_blur() {
    let _guard = WindowFocusTestGuard::acquire();
    assert!(super::blur_while_quick_look(Some("QLPreviewPanel")));
    assert!(super::blur_while_quick_look(Some(
        "_QLPreviewPanelControllerWindow"
    )));
    assert!(!super::blur_while_quick_look(Some("NSWindow")));
    assert!(!super::blur_while_quick_look(None));

    runtime_bridge::show_launcher();
    assert!(runtime_bridge::launcher_is_visible());
    super::on_window_activation_with_key_class(true, None);
    super::on_window_activation_with_key_class(false, Some("QLPreviewPanel".to_string()));
    assert!(runtime_bridge::launcher_is_visible());
    assert!(super::QUICK_LOOK_OPEN.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn quick_look_close_refocuses_hides_or_ignores() {
    use super::QuickLookCloseAction;
    assert_eq!(
        super::quick_look_close_action(false, true, None, false),
        QuickLookCloseAction::Refocus
    );
    assert_eq!(
        super::quick_look_close_action(false, true, Some("QLPreviewPanel"), false),
        QuickLookCloseAction::Refocus
    );
    assert_eq!(
        super::quick_look_close_action(false, false, None, false),
        QuickLookCloseAction::Hide
    );
    assert_eq!(
        super::quick_look_close_action(false, true, Some("NSWindow"), false),
        QuickLookCloseAction::Hide
    );
    assert_eq!(
        super::quick_look_close_action(true, true, None, false),
        QuickLookCloseAction::Ignore
    );
    assert_eq!(
        super::quick_look_close_action(false, true, Some("NSWindow"), true),
        QuickLookCloseAction::Ignore
    );
}
