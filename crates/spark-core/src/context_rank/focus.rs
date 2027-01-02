#[cfg(any(not(target_os = "windows"), test))]
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::context_provider::focus_target;

#[cfg(any(not(target_os = "windows"), test))]
const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(80);
#[cfg(target_os = "macos")]
const MAX_FOCUS_STDOUT_BYTES: u64 = 4096;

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
            run_focus_probe(query_macos_focus_for_app(app)).await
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
///
/// Uses a fixed 24-byte stack buffer so hot-path summon checks perform zero heap allocations.
pub fn is_text_input_role(role: &str) -> bool {
    let mut buf = [0u8; 24];
    let mut len = 0_usize;
    for byte in role.bytes() {
        if byte.is_ascii_alphanumeric() {
            if len >= buf.len() {
                return false;
            }
            buf[len] = byte.to_ascii_lowercase();
            len += 1;
        }
    }
    let slice = &buf[..len];
    let key = slice.strip_prefix(b"ax").unwrap_or(slice);
    matches!(
        key,
        b"textfield"
            | b"textarea"
            | b"combobox"
            | b"searchfield"
            | b"securetextfield"
            | b"textview"
            | b"editabletext"
            | b"textinput"
            | b"edit"
            | b"richedit"
            | b"richedit20w"
            | b"richedit50w"
            | b"richeditd2dpt"
            | b"scintilla"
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
        .filter(|line| !line.is_empty() && !line.chars().any(char::is_control))
        .map(ToString::to_string);
    let role = lines.next().unwrap_or("").trim();
    SummonContext {
        focused_in_text_input: is_text_input_role(role),
        frontmost_app,
        ..SummonContext::default()
    }
}

#[cfg(target_os = "macos")]
async fn query_macos_focus_for_app(
    app: Option<crate::FrontmostAppRef>,
) -> std::io::Result<SummonContext> {
    if let Some(target) = app
        && let Some(pid) = target.pid.filter(|v| *v > 0)
    {
        let frontmost_app = target.name;
        if let Ok(Some(ctx)) = tokio::task::spawn_blocking(move || {
            crate::context_provider::read_focused_ax_role(pid).map(|role| SummonContext {
                focused_in_text_input: is_text_input_role(&role),
                frontmost_app,
                pin_path: None,
            })
        })
        .await
        {
            return Ok(ctx);
        }
    }
    query_macos_focus_osascript().await
}

#[cfg(target_os = "macos")]
async fn query_macos_focus_osascript() -> std::io::Result<SummonContext> {
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;

    let script = "tell application \"System Events\"\n  set fp to first application process whose frontmost is true\n  set r to \"\"\n  try\n    set r to role of (value of attribute \"AXFocusedUIElement\" of fp)\n  end try\n  return (name of fp) & linefeed & r\nend tell";
    let mut child = tokio::process::Command::new("/usr/bin/osascript")
        .args(["-e", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut buf = Vec::with_capacity(128);
    if let Some(stdout) = child.stdout.take() {
        let _ = stdout
            .take(MAX_FOCUS_STDOUT_BYTES)
            .read_to_end(&mut buf)
            .await;
    }
    let status = child.wait().await?;
    Ok(if status.success() {
        parse_focus_output(&String::from_utf8_lossy(&buf))
    } else {
        SummonContext::default()
    })
}

#[cfg(test)]
#[path = "focus_tests.rs"]
mod tests;
