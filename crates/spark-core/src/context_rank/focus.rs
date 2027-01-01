use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};

const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(80);
#[cfg(target_os = "linux")]
const FOCUS_RESTORE_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CapturedFocusTarget {
    window_handle: u64,
    pid: Option<i32>,
    app_id: Option<String>,
}

fn focus_target_slot() -> &'static Mutex<CapturedFocusTarget> {
    static TARGET: OnceLock<Mutex<CapturedFocusTarget>> = OnceLock::new();
    TARGET.get_or_init(|| Mutex::new(CapturedFocusTarget::default()))
}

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
        let mut guard = focus_target_slot()
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *guard = CapturedFocusTarget {
            window_handle,
            pid: pid.filter(|v| *v > 0),
            app_id: app_id
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned),
        };
    }

    /// Restores OS keyboard focus to the most recently remembered external window.
    pub fn restore_last_focus() -> bool {
        let snap = focus_target_slot()
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone();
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
        #[cfg(target_os = "windows")]
        {
            let _ = app_id;
            crate::context_provider::win32_ffi::restore_windows_focus(window_handle, pid)
        }
        #[cfg(target_os = "linux")]
        {
            restore_linux_focus(window_handle, pid, app_id)
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        {
            let _ = (window_handle, pid, app_id);
            false
        }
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
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(summon) = fixture.summon_context()
    {
        return summon;
    }
    #[cfg(target_os = "macos")]
    {
        tokio::time::timeout(FOCUS_PROBE_TIMEOUT, query_macos_focus())
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }
    #[cfg(target_os = "windows")]
    {
        tokio::time::timeout(
            FOCUS_PROBE_TIMEOUT,
            tokio::task::spawn_blocking(crate::context_provider::win32_ffi::query_windows_focus),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        tokio::time::timeout(FOCUS_PROBE_TIMEOUT, async { SummonContext::default() })
            .await
            .unwrap_or_default()
    }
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

#[cfg(any(target_os = "linux", test))]
fn format_x11_window_hex(window_handle: u64) -> Option<String> {
    u32::try_from(window_handle)
        .ok()
        .filter(|id| *id != 0)
        .map(|id| format!("0x{id:08x}"))
}

#[cfg(any(target_os = "linux", test))]
fn parse_wmctrl_window_for_pid(stdout: &str, target_pid: i32) -> Option<String> {
    (target_pid > 0).then_some(())?;
    stdout.lines().find_map(|line| {
        let mut c = line.split_whitespace();
        let (id, desk, pid) = (c.next()?, c.next()?, c.next()?);
        (desk != "-1" && id.starts_with("0x") && pid.parse::<i32>().ok() == Some(target_pid))
            .then(|| id.to_owned())
    })
}

#[cfg(any(target_os = "linux", test))]
fn gnome_activate_eval_script(window_handle: u64, pid: Option<i32>) -> Option<String> {
    let p = pid.filter(|v| *v > 0).unwrap_or(0);
    (window_handle != 0 || p != 0).then(|| {
        format!(
            "(() => {{ let t = null; for (const a of global.get_window_actors()) {{ const w = a.meta_window; if (!w) continue; if ({window_handle} > 0 && w.get_stable_sequence() === {window_handle}) {{ t = w; break; }} if (!t && {p} > 0 && w.get_pid() === {p}) t = w; }} if (!t) return 'miss'; if (t.minimized) t.unminimize(); t.activate(global.get_current_time()); return 'ok'; }})()"
        )
    })
}

#[cfg(any(target_os = "linux", test))]
fn freedesktop_dbus_app_path(app_id: &str) -> Option<(String, String)> {
    let base = app_id.trim().trim_end_matches(".desktop");
    let valid = base.split('.').count() >= 2
        && !base.contains('/')
        && base
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    valid.then(|| {
        (
            base.to_owned(),
            format!("/{}", base.replace('.', "/").replace('-', "_")),
        )
    })
}

#[cfg(target_os = "linux")]
fn restore_linux_focus(window_handle: u64, pid: Option<i32>, app_id: Option<&str>) -> bool {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .ok()
            .is_some_and(|s| s.eq_ignore_ascii_case("wayland"));
    if wayland && restore_gnome_focus(window_handle, pid, app_id) {
        return true;
    }
    restore_x11_focus(window_handle, pid)
        || (!wayland && restore_gnome_focus(window_handle, pid, app_id))
}

#[cfg(target_os = "linux")]
fn restore_gnome_focus(window_handle: u64, pid: Option<i32>, app_id: Option<&str>) -> bool {
    use crate::context_provider::run_command_utf8 as run;
    if let Ok(seq) = u32::try_from(window_handle)
        && seq > 0
        && run(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.gnome.Shell",
                "--object-path",
                "/org/gnome/Shell/Extensions/Windows",
                "--method",
                "org.gnome.Shell.Extensions.Windows.Activate",
                &seq.to_string(),
            ],
            FOCUS_RESTORE_TIMEOUT,
        )
        .is_some()
    {
        return true;
    }
    if let Some(script) = gnome_activate_eval_script(window_handle, pid)
        && run(
            "gdbus",
            &[
                "call",
                "--session",
                "--dest",
                "org.gnome.Shell",
                "--object-path",
                "/org/gnome/Shell",
                "--method",
                "org.gnome.Shell.Eval",
                &script,
            ],
            FOCUS_RESTORE_TIMEOUT,
        )
        .is_some_and(|out| out.contains("true") && out.contains("ok"))
    {
        return true;
    }
    app_id
        .and_then(freedesktop_dbus_app_path)
        .is_some_and(|(bus, path)| {
            run(
                "gdbus",
                &[
                    "call",
                    "--session",
                    "--dest",
                    &bus,
                    "--object-path",
                    &path,
                    "--method",
                    "org.freedesktop.Application.Activate",
                    "{}",
                ],
                FOCUS_RESTORE_TIMEOUT,
            )
            .is_some()
        })
}

#[cfg(target_os = "linux")]
fn restore_x11_focus(window_handle: u64, pid: Option<i32>) -> bool {
    use crate::context_provider::run_command_utf8 as run;
    let hex = format_x11_window_hex(window_handle).or_else(|| {
        parse_wmctrl_window_for_pid(&run("wmctrl", &["-lp"], FOCUS_RESTORE_TIMEOUT)?, pid?)
    });
    if let Some(ref id) = hex
        && (run("wmctrl", &["-i", "-a", id], FOCUS_RESTORE_TIMEOUT).is_some()
            || run("xdotool", &["windowactivate", id], FOCUS_RESTORE_TIMEOUT).is_some())
    {
        return true;
    }
    pid.filter(|v| *v > 0).is_some_and(|p| {
        run(
            "xdotool",
            &[
                "search",
                "--onlyvisible",
                "--pid",
                &p.to_string(),
                "windowactivate",
            ],
            FOCUS_RESTORE_TIMEOUT,
        )
        .is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let wmctrl = "0x01200003 -1 1000 host Desktop\n0x0340000a 0 4242 host Editor\n";
        assert_eq!(
            parse_wmctrl_window_for_pid(wmctrl, 4242).as_deref(),
            Some("0x0340000a")
        );
        assert!(parse_wmctrl_window_for_pid(wmctrl, 1000).is_none());
        assert!(gnome_activate_eval_script(17, Some(4242)).is_some());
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
    async fn detect_summon_context_returns_within_bound() {
        let started = std::time::Instant::now();
        let _ = detect_summon_context().await;
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
