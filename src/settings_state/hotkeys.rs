use super::super::*;

pub(crate) const SYNC_PLUGIN_HOTKEYS_SENTINEL: &str = "__sync_plugin_hotkeys__";

impl State {
    pub(crate) fn do_open_keyboard_settings(&mut self) {
        match crate::runtime_bridge::open_keyboard_settings() {
            Ok(view) => self.apply_hotkey_view(view, "Opened Keyboard settings"),
            Err(err) => self.status_toast = format!("Could not open Keyboard settings: {err}"),
        }
    }

    pub(crate) fn do_disable_spotlight_and_bind_cmd_space(&mut self) {
        match crate::runtime_bridge::disable_spotlight_and_bind_cmd_space() {
            Ok(view) => {
                let failures = crate::hotkey_backend::sync_live_hotkeys_from_runtime();
                self.apply_hotkey_view_with_failures(
                    view,
                    &failures,
                    "Active hotkey bound to Cmd+Space",
                );
            }
            Err(err) => self.status_toast = format!("Could not disable Spotlight: {err}"),
        }
    }

    pub(crate) fn do_restore_spotlight_hotkey(&mut self) {
        match crate::runtime_bridge::restore_spotlight_hotkey() {
            Ok(view) => {
                let failures = crate::hotkey_backend::sync_live_hotkeys_from_runtime();
                self.apply_hotkey_view_with_failures(view, &failures, "Spotlight hotkey restored");
            }
            Err(err) => self.status_toast = format!("Could not restore Spotlight: {err}"),
        }
    }

    pub(crate) fn do_choose_custom_hotkey(&mut self, shortcut: String) {
        if shortcut == SYNC_PLUGIN_HOTKEYS_SENTINEL {
            let failures = crate::hotkey_backend::sync_live_hotkeys_from_runtime();
            let view = crate::runtime_bridge::current_hotkey_view();
            self.apply_hotkey_view_with_failures(view, &failures, "Plugin hotkeys updated");
            return;
        }
        match crate::runtime_bridge::choose_custom_hotkey(&shortcut) {
            Ok(view) => {
                let failures = crate::hotkey_backend::sync_live_hotkeys_from_runtime();
                self.apply_hotkey_view_with_failures(
                    view,
                    &failures,
                    &format!("Active hotkey updated to {shortcut}"),
                );
            }
            Err(err) => self.status_toast = format!("Hotkey not applied: {err}"),
        }
    }

    pub(crate) fn apply_hotkey_view_with_failures(
        &mut self,
        view: crate::runtime_bridge::HotkeyView,
        failures: &[(String, String)],
        ok_toast: &str,
    ) {
        let failure = failures
            .iter()
            .find_map(|(id, msg)| (id == crate::TOGGLE_HOTKEY_ID).then_some(msg.as_str()))
            .or_else(|| failures.first().map(|(_, msg)| msg.as_str()));
        self.apply_hotkey_view(view, failure.unwrap_or(ok_toast));
    }

    pub(crate) fn apply_hotkey_view(
        &mut self,
        mut view: crate::runtime_bridge::HotkeyView,
        toast: &str,
    ) {
        if let Some(alert) = crate::hotkey_backend::active_registration_alert()
            && !view.hotkey_guidance.contains("Registration issue:")
        {
            view.hotkey_guidance = format!("{alert} {}", view.hotkey_guidance);
        }
        self.active_hotkey = view.active_hotkey;
        self.spotlight_conflict = view.spotlight_conflict;
        self.spotlight_disabled_by_spark = view.spotlight_disabled_by_spark;
        self.hotkey_guidance = view.hotkey_guidance;
        if toast.is_empty() {
            return;
        }
        self.status_toast = toast.to_string();
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::State;
    use super::SYNC_PLUGIN_HOTKEYS_SENTINEL;
    use crate::runtime_bridge::HotkeyView;

    struct RestoreHotkeyGuard(String);
    impl Drop for RestoreHotkeyGuard {
        fn drop(&mut self) {
            let _ = crate::runtime_bridge::choose_custom_hotkey(&self.0);
        }
    }

    #[test]
    fn custom_hotkey_updates_immediately_without_restart_required_toast() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let prior = crate::runtime_bridge::current_hotkey_view().active_hotkey;
        let _restore = RestoreHotkeyGuard(prior);

        let mut state = State::default();
        state.choose_custom_hotkey("Ctrl+Space".to_string());
        assert_eq!(state.active_hotkey, "Ctrl+Space");
        assert_eq!(state.status_toast, "Active hotkey updated to Ctrl+Space");

        state.choose_custom_hotkey("   ".to_string());
        assert_eq!(state.active_hotkey, "Ctrl+Space");
        assert!(
            state.status_toast.starts_with("Hotkey not applied:")
                && state.status_toast.contains("shortcut must not be empty"),
            "unexpected toast: {}",
            state.status_toast
        );

        state.choose_custom_hotkey(SYNC_PLUGIN_HOTKEYS_SENTINEL.to_string());
        assert_eq!(state.active_hotkey, "Ctrl+Space");
        assert_eq!(state.status_toast, "Plugin hotkeys updated");
    }

    #[test]
    fn apply_hotkey_view_prioritizes_launcher_failure_over_plugin_failure() {
        let view = || HotkeyView {
            active_hotkey: "Alt+Space".into(),
            spotlight_conflict: false,
            spotlight_disabled_by_spark: false,
            hotkey_guidance: "Base guidance.".into(),
            show_onboarding: false,
        };
        let mut state = State::default();
        let failures = vec![
            (
                "plugin:clipboard".into(),
                "Registration issue: clipboard conflict".into(),
            ),
            (
                crate::TOGGLE_HOTKEY_ID.into(),
                "Registration issue: launcher conflict".into(),
            ),
        ];
        state.apply_hotkey_view_with_failures(view(), &failures, "ok");
        assert_eq!(state.status_toast, "Registration issue: launcher conflict");

        state.apply_hotkey_view_with_failures(view(), &failures[..1], "ok");
        assert_eq!(state.status_toast, "Registration issue: clipboard conflict");
    }
}
