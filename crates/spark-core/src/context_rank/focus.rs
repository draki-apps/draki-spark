use std::time::Duration;

use serde::{Deserialize, Serialize};

const FOCUS_PROBE_TIMEOUT: Duration = Duration::from_millis(80);

/// Snapshot of the focused UI element at the moment Spark is summoned.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummonContext {
    pub focused_in_text_input: bool,
    pub frontmost_app: Option<String>,
    /// Finder child to keep visible while browsing its parent directory.
    ///
    /// `#[serde(default)]` keeps older snapshots and `SummonContext { .. }` updates working.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin_path: Option<String>,
}

/// Returns whether an accessibility role is an editable text control.
///
/// Accepts AX roles (`AXTextField`, `AXTextArea`, `AXComboBox`, `AXSearchField`,
/// `AXSecureTextField`, `AXTextView`) and the same names without the `AX` prefix or
/// with spaces (`text field`).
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
    )
}

/// Best-effort focus probe. Never blocks the caller for more than 80ms.
///
/// On macOS this asks System Events for the frontmost app and the focused element's
/// accessibility role. Permission denial, probe failure, timeout, and non-macOS hosts
/// all resolve to [`SummonContext::default`] (`focused_in_text_input = false`).
pub async fn detect_summon_context() -> SummonContext {
    if let Some(fixture) = crate::bdd_fixture::active()
        && let Some(summon) = fixture.summon_context()
    {
        return summon;
    }
    #[cfg(target_os = "macos")]
    {
        match tokio::time::timeout(FOCUS_PROBE_TIMEOUT, query_macos_focus()).await {
            Ok(Ok(ctx)) => ctx,
            Ok(Err(_)) | Err(_) => SummonContext::default(),
        }
    }
    #[cfg(not(target_os = "macos"))]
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
    let script = r#"tell application "System Events"
  set frontProc to first application process whose frontmost is true
  set appName to name of frontProc
  set roleName to ""
  try
    set roleName to role of (value of attribute "AXFocusedUIElement" of frontProc)
  end try
  return appName & linefeed & roleName
end tell"#;

    let output = tokio::process::Command::new("/usr/bin/osascript")
        .arg("-e")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output()
        .await?;
    if !output.status.success() {
        return Ok(SummonContext::default());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_focus_output(&stdout))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{SummonContext, detect_summon_context, is_text_input_role, parse_focus_output};

    #[test]
    fn text_input_roles_cover_editable_controls_only() {
        for role in [
            "AXTextField",
            "AXTextArea",
            "AXComboBox",
            "AXSearchField",
            "AXSecureTextField",
            "AXTextView",
            "axtextfield",
            "text field",
            "Text Area",
            "combo box",
            "search field",
            "editable text",
            "text input",
        ] {
            assert!(is_text_input_role(role), "{role} should be editable text");
        }
        for role in [
            "",
            "AXStaticText",
            "AXButton",
            "AXWindow",
            "AXGroup",
            "AXWebArea",
            "AXList",
            "static text",
            "button",
        ] {
            assert!(
                !is_text_input_role(role),
                "{role} should not be editable text"
            );
        }
    }

    #[test]
    fn focus_probe_output_parses_app_and_role() {
        let focused = parse_focus_output("Notes\nAXTextField\n");
        assert!(focused.focused_in_text_input);
        assert_eq!(focused.frontmost_app.as_deref(), Some("Notes"));

        let window = parse_focus_output("Finder\nAXWindow\n");
        assert!(!window.focused_in_text_input);
        assert_eq!(window.frontmost_app.as_deref(), Some("Finder"));

        assert_eq!(parse_focus_output("   \n"), SummonContext::default());
        assert!(!parse_focus_output("Terminal\n").focused_in_text_input);
    }

    #[test]
    fn summon_context_deserializes_without_pin_path() {
        let ctx: SummonContext =
            serde_json::from_str(r#"{"focused_in_text_input":true,"frontmost_app":"Notes"}"#)
                .expect("legacy summon context");
        assert!(ctx.focused_in_text_input);
        assert_eq!(ctx.frontmost_app.as_deref(), Some("Notes"));
        assert!(ctx.pin_path.is_none());
        let encoded = serde_json::to_string(&SummonContext::default()).expect("encode");
        assert!(!encoded.contains("pin_path"));
    }

    #[tokio::test]
    async fn detect_summon_context_returns_within_bound() {
        let started = std::time::Instant::now();
        let ctx = detect_summon_context().await;
        assert!(started.elapsed() < Duration::from_secs(2));
        let _ = ctx.frontmost_app;
    }
}
