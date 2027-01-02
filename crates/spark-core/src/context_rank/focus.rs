#[cfg(any(not(target_os = "windows"), test))]
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::context_provider::focus_target;

#[cfg(any(not(target_os = "windows"), test))]
const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(80);

/// Snapshot of the focused UI element at the moment Spark is summoned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonContext {
    pub focused_in_text_input: bool,
    pub frontmost_app: Option<String>,
    /// Finder child to keep visible while browsing its parent directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_path: Option<String>,
}

impl SummonContext {
    /// Records the pre-summon window handle / XID / sequence and process identity
    /// so focus can be restored after Spark hides its launcher panel.
    pub fn remember_focus_target(window_handle: u64, pid: Option<i32>, app_id: Option<&str>) {
        Self::remember_focus_target_with_title(window_handle, pid, app_id, None);
    }

    /// Records the pre-summon window identity and title synchronously before Spark
    /// activates its launcher window and steals foreground focus.
    pub fn remember_focus_target_with_title(
        window_handle: u64,
        pid: Option<i32>,
        app_id: Option<&str>,
        window_title: Option<&str>,
    ) {
        focus_target::remember_focus_target_with_title(window_handle, pid, app_id, window_title);
    }

    /// Returns the most recently captured `(window_handle, pid, app_id, window_title)`.
    pub fn last_focus_target() -> (u64, Option<i32>, Option<String>, Option<String>) {
        let snap = focus_target::snapshot_focus_target();
        (snap.window_handle, snap.pid, snap.app_id, snap.window_title)
    }

    /// Pre-summon native window handle when the captured snapshot belongs to `app`.
    pub fn pre_summon_hwnd_for(app: &crate::FrontmostAppRef) -> Option<u64> {
        focus_target::pre_summon_hwnd_for(app)
    }

    /// Pre-summon window title when the captured snapshot belongs to `app`.
    pub fn pre_summon_title_for(app: &crate::FrontmostAppRef) -> Option<String> {
        focus_target::pre_summon_title_for(app)
    }

    /// Best-effort focus probe scoped to the pre-summon `app` when available.
    pub async fn detect_for_app(app: Option<crate::FrontmostAppRef>) -> Self {
        if let Some(fixture) = crate::bdd_fixture::active()
            && let Some(summon) = fixture.summon_context()
        {
            return summon;
        }
        #[cfg(target_os = "macos")]
        {
            let _ = app;
            run_focus_probe(query_macos_focus()).await
        }
        #[cfg(target_os = "windows")]
        {
            focus_target::detect_windows_focus_for_app(app).await
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = app;
            run_focus_probe(async { Ok(Self::default()) }).await
        }
    }

    /// Restores OS keyboard focus to the most recently remembered external window.
    pub fn restore_last_focus() -> bool {
        let snap = focus_target::snapshot_focus_target();
        Self::restore_window_focus(snap.window_handle, snap.pid, snap.app_id.as_deref())
    }

    /// Restores OS keyboard focus to `window_handle` / `pid` / `app_id`.
    ///
    /// On Windows this delegates to Win32 `ShowWindow(SW_RESTORE)` + `SetForegroundWindow`.
    /// On Linux this uses GNOME Shell D-Bus `Activate` / `Eval` on Wayland and
    /// `wmctrl -i -a` / `xdotool windowactivate` on X11.
    pub fn restore_window_focus(
        window_handle: u64,
        pid: Option<i32>,
        app_id: Option<&str>,
    ) -> bool {
        focus_target::restore_window_focus(window_handle, pid, app_id)
    }
}

/// Returns whether an accessibility role or Win32 control class is editable text.
pub fn is_text_input_role(role: &str) -> bool {
    let compact: String = role
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let key = compact.strip_prefix("ax").unwrap_or(compact.as_str());
    matches!(
        key,
        "textfield"
            | "textarea"
            | "combobox"
            | "searchfield"
            | "securetextfield"
            | "textview"
            | "editabletext"
            | "textinput"
            | "edit"
            | "richedit"
            | "richedit20w"
            | "richedit50w"
            | "richeditd2dpt"
            | "scintilla"
    )
}

/// Best-effort focus probe. Never blocks the caller for more than 80ms.
pub async fn detect_summon_context() -> SummonContext {
    SummonContext::detect_for_app(None).await
}

#[cfg(any(not(target_os = "windows"), test))]
async fn run_focus_probe<F>(probe: F) -> SummonContext
where
    F: std::future::Future<Output = std::io::Result<SummonContext>>,
{
    tokio::time::timeout(FOCUS_PROBE_TIMEOUT, probe)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

#[cfg(any(target_os = "macos", test))]
fn parse_focus_output(stdout: &str) -> SummonContext {
    let mut lines = stdout.lines();
    let frontmost_app = lines
        .next()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(ToString::to_string);
    let role = lines.next().unwrap_or("").trim();
    SummonContext {
        focused_in_text_input: is_text_input_role(role),
        frontmost_app,
        ..SummonContext::default()
    }
}

#[cfg(target_os = "macos")]
async fn query_macos_focus() -> std::io::Result<SummonContext> {
    let script = "tell application \"System Events\"\n  set fp to first application process whose frontmost is true\n  set r to \"\"\n  try\n    set r to role of (value of attribute \"AXFocusedUIElement\" of fp)\n  end try\n  return (name of fp) & linefeed & r\nend tell";
    let out = tokio::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    Ok(if out.status.success() {
        parse_focus_output(&String::from_utf8_lossy(&out.stdout))
    } else {
        SummonContext::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context_provider::focus_target::{
        FocusSlotTestGuard, format_x11_window_hex, freedesktop_dbus_app_path,
        gnome_activate_eval_script, parse_wmctrl_window_for_pid,
    };

    #[test]
    fn text_input_roles_and_focus_helpers_parse_cleanly() {
        for role in [
            "AXTextField",
            "AXTextArea",
            "AXComboBox",
            "AXSearchField",
            "AXSecureTextField",
            "AXTextView",
            "text field",
            "editable text",
            "Edit",
            "RichEdit20W",
            "Scintilla",
        ] {
            assert!(is_text_input_role(role), "{role}");
        }
        for role in ["", "AXStaticText", "AXButton", "AXWindow", "button"] {
            assert!(!is_text_input_role(role), "{role}");
        }
        let focused = parse_focus_output("Notes\nAXTextField\n");
        assert!(focused.focused_in_text_input);
        assert_eq!(focused.frontmost_app.as_deref(), Some("Notes"));
        assert!(!parse_focus_output("Finder\nAXWindow\n").focused_in_text_input);
        assert_eq!(parse_focus_output("   \n"), SummonContext::default());
        let ctx: SummonContext =
            serde_json::from_str(r#"{"focused_in_text_input":true,"frontmost_app":"Notes"}"#)
                .unwrap();
        assert!(ctx.focused_in_text_input && ctx.pin_path.is_none());
        assert_eq!(
            format_x11_window_hex(0x02a0_0007).as_deref(),
            Some("0x02a00007")
        );
        assert!(format_x11_window_hex(0).is_none());
        assert!(format_x11_window_hex(u64::from(u32::MAX) + 1).is_none());
        let wmctrl = "0x01200003 -1 1000 host Desktop\n0x0340000a 0 4242 host Editor\n";
        assert_eq!(
            parse_wmctrl_window_for_pid(wmctrl, 4242).as_deref(),
            Some("0x0340000a")
        );
        assert!(parse_wmctrl_window_for_pid(wmctrl, 1000).is_none());
        let script = gnome_activate_eval_script(17, Some(4242)).expect("eval script");
        assert!(script.contains("w.get_stable_sequence() === 17"));
        assert!(script.contains("w.get_pid() === 4242"));
        assert!(script.contains("t.activate(global.get_current_time())"));
        assert!(script.contains("return 'ok'"));
        assert!(gnome_activate_eval_script(0, None).is_none());
        assert!(gnome_activate_eval_script(0, Some(-1)).is_none());
        assert_eq!(
            freedesktop_dbus_app_path("org.gnome.Nautilus.desktop"),
            Some((
                "org.gnome.Nautilus".to_owned(),
                "/org/gnome/Nautilus".to_owned()
            ))
        );
        assert!(freedesktop_dbus_app_path("/usr/bin/nautilus").is_none());
    }

    #[tokio::test]
    async fn focus_probe_resolves_output_and_falls_back_on_error_or_timeout() {
        let ok_ctx =
            run_focus_probe(async { Ok(parse_focus_output("Notes\nAXTextField\n")) }).await;
        assert_eq!(
            ok_ctx,
            SummonContext {
                focused_in_text_input: true,
                frontmost_app: Some("Notes".to_owned()),
                pin_path: None,
            }
        );
        let err_ctx = run_focus_probe(async { Err(std::io::Error::other("ax denied")) }).await;
        assert_eq!(err_ctx, SummonContext::default());
        let timed_out =
            run_focus_probe(std::future::pending::<std::io::Result<SummonContext>>()).await;
        assert_eq!(timed_out, SummonContext::default());

        let fixture = crate::bdd_fixture::BddFixture {
            active_context: Some(crate::bdd_fixture::FixtureContext {
                frontmost_app: Some("Editor".to_owned()),
                text_field_focused: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let runtime = crate::bdd_fixture::BddFixtureRuntime::new(fixture);
        let detected =
            crate::bdd_fixture::with_test_fixture_async(runtime, detect_summon_context()).await;
        assert_eq!(
            detected,
            SummonContext {
                focused_in_text_input: true,
                frontmost_app: Some("Editor".to_owned()),
                pin_path: None,
            }
        );
    }

    #[test]
    fn focus_target_snapshot_matches_pid_or_app_id_and_rejects_stale_apps() {
        let _guard = FocusSlotTestGuard::acquire();
        SummonContext::remember_focus_target_with_title(
            0x30030,
            Some(9182),
            Some("org.gnome.Nautilus.desktop"),
            Some("  beta — Files  "),
        );
        assert_eq!(
            SummonContext::last_focus_target(),
            (
                0x30030,
                Some(9182),
                Some("org.gnome.Nautilus.desktop".to_owned()),
                Some("beta — Files".to_owned())
            )
        );
        let same_pid = crate::FrontmostAppRef {
            pid: Some(9182),
            bundle_id: Some("org.gnome.Nautilus".to_owned()),
            name: Some("Files".to_owned()),
        };
        let other_pid = crate::FrontmostAppRef {
            pid: Some(7777),
            bundle_id: Some("org.gnome.Nautilus".to_owned()),
            name: Some("Files".to_owned()),
        };
        assert_eq!(SummonContext::pre_summon_hwnd_for(&same_pid), Some(0x30030));
        assert_eq!(
            SummonContext::pre_summon_title_for(&same_pid).as_deref(),
            Some("beta — Files")
        );
        assert_eq!(SummonContext::pre_summon_hwnd_for(&other_pid), None);
        assert_eq!(SummonContext::pre_summon_title_for(&other_pid), None);

        SummonContext::remember_focus_target_with_title(
            0x02a0_0007,
            Some(0),
            Some("org.gnome.Nautilus.desktop"),
            Some("Downloads"),
        );
        let x11_no_pid = crate::FrontmostAppRef {
            pid: Some(0),
            bundle_id: Some("org.gnome.Nautilus".to_owned()),
            name: Some("Files".to_owned()),
        };
        assert_eq!(
            SummonContext::pre_summon_hwnd_for(&x11_no_pid),
            Some(0x02a0_0007)
        );
        assert_eq!(
            SummonContext::pre_summon_title_for(&x11_no_pid).as_deref(),
            Some("Downloads")
        );

        let missing_pid = crate::FrontmostAppRef {
            pid: None,
            bundle_id: Some("org.gnome.Nautilus".to_owned()),
            name: Some("Files".to_owned()),
        };
        SummonContext::remember_focus_target_with_title(
            0x30030,
            Some(9182),
            Some("org.gnome.Nautilus.desktop"),
            Some("beta — Files"),
        );
        assert_eq!(SummonContext::pre_summon_hwnd_for(&missing_pid), None);
        assert_eq!(SummonContext::pre_summon_title_for(&missing_pid), None);

        SummonContext::remember_focus_target_with_title(
            0,
            Some(0),
            Some("org.gnome.Nautilus.desktop"),
            Some("Downloads"),
        );
        assert_eq!(SummonContext::pre_summon_hwnd_for(&x11_no_pid), None);
        assert_eq!(
            SummonContext::pre_summon_title_for(&x11_no_pid).as_deref(),
            Some("Downloads")
        );
    }
}
