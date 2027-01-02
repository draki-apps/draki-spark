//! Process-level distinction between hermetic headless test execution (`SPARK_HEADLESS_TEST`)
//! and live Draki DevTools inspection (`DRAKI_DEVTOOLS`).
//!
//! `SPARK_HEADLESS_TEST=1` (plus `cfg!(test)` for unit-test autostart isolation) governs hermetic
//! test mode: it disables OS tray, global hotkeys, single-instance locking, Dock/task-switcher
//! exclusion, and focus-loss auto-hide, uses `InMemoryAutostartBackend`, keeps the launcher open
//! alongside Settings for multi-window BDD assertions, and pins `"system"` locale to `"en"`.
//!
//! `DRAKI_DEVTOOLS=1` (without `SPARK_HEADLESS_TEST=1`) enables live DevTools inspection on a real
//! Spark instance while preserving real tray, global hotkey, single-instance, window focus, system
//! locale, and OS autostart behavior.

/// Environment flag enabling hermetic headless/BDD test mode (`1`, `true`, `yes`).
pub const HEADLESS_TEST_ENV: &str = "SPARK_HEADLESS_TEST";

/// Environment flag enabling the embedded Draki DevTools loopback server (`1`, `true`, `yes`).
pub const DEVTOOLS_ENV: &str = "DRAKI_DEVTOOLS";

/// Explicit port override for the embedded Draki DevTools loopback server.
pub const DEVTOOLS_PORT_ENV: &str = "DRAKI_DEVTOOLS_PORT";

/// Returns `true` when an environment toggle string is explicitly truthy (`1`, `true`, `yes`).
pub fn is_truthy_env(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed == "1" || trimmed.eq_ignore_ascii_case("true") || trimmed.eq_ignore_ascii_case("yes")
}

/// Resolved runtime integration policy derived from compile-time test configuration and env flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionPolicy {
    /// `SPARK_HEADLESS_TEST` is explicitly truthy (`1`, `true`, `yes`).
    pub headless_test: bool,
    /// `DRAKI_DEVTOOLS` is truthy or `DRAKI_DEVTOOLS_PORT` is non-empty.
    pub devtools_requested: bool,
    /// Disables OS tray, global hotkeys, single-instance lock, switcher exclusion, focus-loss
    /// auto-hide, and `--hidden` startup hiding in `main()`.
    pub disable_os_integrations: bool,
    /// Uses `InMemoryAutostartBackend` instead of `SystemAutostartBackend` so unit and BDD tests
    /// never read or mutate host LaunchAgents, XDG autostart files, or Windows Registry entries.
    pub use_in_memory_autostart: bool,
    /// Keeps the floating launcher visible when opening Settings and re-shows it when closing
    /// Settings so multi-window headless BDD assertions can inspect both windows simultaneously.
    pub keep_launcher_open_with_settings: bool,
    /// Locks `"system"` locale preference to `"en"` so headless BDD assertions stay deterministic
    /// regardless of the host OS display language.
    pub lock_system_locale_to_english: bool,
}

impl SessionPolicy {
    /// Evaluates [`SessionPolicy`] against `cfg!(test)` and the current process environment.
    pub fn from_env() -> Self {
        Self::from_lookup(cfg!(test), |key| std::env::var(key).ok())
    }

    /// Pure evaluator for [`SessionPolicy`] used by [`Self::from_env`] and hermetic unit tests.
    pub fn from_lookup(is_unit_test: bool, get: impl Fn(&str) -> Option<String>) -> Self {
        let headless_test = get(HEADLESS_TEST_ENV).is_some_and(|val| is_truthy_env(&val));
        let devtools_requested = get(DEVTOOLS_ENV).is_some_and(|val| is_truthy_env(&val))
            || get(DEVTOOLS_PORT_ENV).is_some_and(|val| !val.trim().is_empty());

        Self {
            headless_test,
            devtools_requested,
            disable_os_integrations: headless_test,
            use_in_memory_autostart: is_unit_test || headless_test,
            keep_launcher_open_with_settings: headless_test,
            lock_system_locale_to_english: headless_test,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn policy_with(is_unit_test: bool, vars: &[(&str, &str)]) -> SessionPolicy {
        let map: HashMap<&str, &str> = vars.iter().copied().collect();
        SessionPolicy::from_lookup(is_unit_test, |key| map.get(key).map(|v| (*v).to_string()))
    }

    #[test]
    fn truthy_env_accepts_canonical_tokens_and_rejects_disabled_values() {
        for truthy in ["1", "true", "TRUE", "yes", " Yes \n"] {
            assert!(is_truthy_env(truthy), "expected truthy: {truthy:?}");
        }
        for falsy in ["", "   ", "0", "false", "FALSE", "no", "off", "2"] {
            assert!(!is_truthy_env(falsy), "expected falsy: {falsy:?}");
        }
    }

    #[test]
    fn default_production_session_enables_all_real_os_integrations() {
        let policy = policy_with(false, &[]);
        assert_eq!(
            policy,
            SessionPolicy {
                headless_test: false,
                devtools_requested: false,
                disable_os_integrations: false,
                use_in_memory_autostart: false,
                keep_launcher_open_with_settings: false,
                lock_system_locale_to_english: false,
            }
        );
    }

    #[test]
    fn draki_devtools_alone_preserves_tray_hotkeys_single_instance_locale_and_autostart() {
        for vars in [
            &[(DEVTOOLS_ENV, "1")][..],
            &[(DEVTOOLS_ENV, "true"), (HEADLESS_TEST_ENV, "0")][..],
            &[(DEVTOOLS_PORT_ENV, "9229"), (HEADLESS_TEST_ENV, "")][..],
        ] {
            let policy = policy_with(false, vars);
            assert!(policy.devtools_requested, "vars={vars:?}");
            assert!(!policy.headless_test, "vars={vars:?}");
            assert!(!policy.disable_os_integrations, "vars={vars:?}");
            assert!(!policy.use_in_memory_autostart, "vars={vars:?}");
            assert!(!policy.keep_launcher_open_with_settings, "vars={vars:?}");
            assert!(!policy.lock_system_locale_to_english, "vars={vars:?}");
        }
    }

    #[test]
    fn spark_headless_test_enables_hermetic_mode_with_or_without_devtools() {
        let headless_only = policy_with(false, &[(HEADLESS_TEST_ENV, "1")]);
        assert_eq!(
            headless_only,
            SessionPolicy {
                headless_test: true,
                devtools_requested: false,
                disable_os_integrations: true,
                use_in_memory_autostart: true,
                keep_launcher_open_with_settings: true,
                lock_system_locale_to_english: true,
            }
        );

        let bdd_session = policy_with(false, &[(HEADLESS_TEST_ENV, "1"), (DEVTOOLS_ENV, "1")]);
        assert_eq!(
            bdd_session,
            SessionPolicy {
                headless_test: true,
                devtools_requested: true,
                disable_os_integrations: true,
                use_in_memory_autostart: true,
                keep_launcher_open_with_settings: true,
                lock_system_locale_to_english: true,
            }
        );
    }

    #[test]
    fn unit_test_build_isolates_autostart_without_forcing_headless_ui_overrides() {
        let unit_policy = policy_with(true, &[]);
        assert!(!unit_policy.headless_test);
        assert!(!unit_policy.disable_os_integrations);
        assert!(unit_policy.use_in_memory_autostart);
        assert!(!unit_policy.keep_launcher_open_with_settings);
        assert!(!unit_policy.lock_system_locale_to_english);
    }

    #[test]
    fn invalid_utf8_cjk_and_whitespace_port_fall_back_safely() {
        for invalid in ["是", "\0true", "tru\u{00E9}", "yes!", "11", "  0  "] {
            assert!(!is_truthy_env(invalid), "expected falsy: {invalid:?}");
        }
        for valid in ["  \t1\r\n", "tRuE", "yEs"] {
            assert!(is_truthy_env(valid), "expected truthy: {valid:?}");
        }
        let policy = policy_with(
            false,
            &[(HEADLESS_TEST_ENV, "maybe"), (DEVTOOLS_PORT_ENV, "   \t ")],
        );
        assert!(!policy.headless_test && !policy.devtools_requested);
        assert!(!policy.disable_os_integrations);
    }
}
