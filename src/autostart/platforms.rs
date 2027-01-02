//! Cross-OS autostart formatters and validators for Linux XDG `.desktop` entries,
//! macOS `LaunchAgents` property lists, and Windows `Run` registry command lines.
//!
//! All helpers in this module are pure and platform-agnostic so deterministic unit
//! tests verify every OS's escaping, quoting, and path-validation invariants everywhere.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

const XDG_RESERVED_CHARS: &[char] = &[
    ' ', '\t', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`',
    '=',
];

/// Resolves the Linux XDG autostart directory, honoring valid absolute `$XDG_CONFIG_HOME`
/// and falling back to `$HOME/.config/autostart`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn resolve_xdg_autostart_dir_with(
    xdg_config_home: Option<&OsStr>,
    home_dir: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(raw) = xdg_config_home
        && let Some(valid) = validate_clean_unix_dir(raw)
    {
        return Ok(valid.join("autostart"));
    }
    let home = home_dir.ok_or_else(|| "unable to locate user home directory".to_string())?;
    if !home.is_absolute() {
        return Err("user home directory must be absolute".to_string());
    }
    Ok(home.join(".config").join("autostart"))
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn validate_clean_unix_dir(raw: &OsStr) -> Option<PathBuf> {
    let text = raw.to_str()?;
    if text.trim().is_empty() || !text.starts_with('/') || text.chars().any(char::is_control) {
        return None;
    }
    let path = Path::new(text);
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    Some(path.to_path_buf())
}

/// Quotes a single token for a Freedesktop `.desktop` `Exec=` line, escaping both the
/// Desktop Entry `string` layer and the `Exec` argument parser layer while doubling `%`.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn quote_xdg_exec_arg(arg: &str) -> Result<String, String> {
    if arg.chars().any(|ch| matches!(ch, '\0' | '\r' | '\n')) {
        return Err("XDG Exec token must not contain NUL, CR, or LF characters".to_string());
    }
    let needs_quotes = arg.is_empty() || arg.chars().any(|ch| XDG_RESERVED_CHARS.contains(&ch));
    if !needs_quotes {
        return Ok(arg.replace('%', "%%"));
    }

    let mut out = String::with_capacity(arg.len() + 8);
    out.push('"');
    for ch in arg.chars() {
        match ch {
            '\\' => out.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                out.push_str("\\\\");
                out.push(ch);
            }
            '\t' => out.push_str("\\t"),
            '%' => out.push_str("%%"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    Ok(out)
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
fn escape_xdg_desktop_string(value: &str) -> Result<String, String> {
    if value.contains('\0') {
        return Err("Desktop Entry string must not contain NUL bytes".to_string());
    }
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    Ok(out)
}

/// Builds a Freedesktop-compliant XDG autostart `.desktop` file payload.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn build_xdg_desktop_entry(
    app_name: &str,
    app_path: &Path,
    args: &[String],
) -> Result<String, String> {
    if app_name.trim().is_empty()
        || app_name.contains(['/', '\\'])
        || app_name.chars().any(char::is_control)
    {
        return Err("invalid XDG desktop application identifier".to_string());
    }
    let path_str = app_path
        .to_str()
        .ok_or_else(|| "executable path must be valid UTF-8".to_string())?;
    if !path_str.starts_with('/') || path_str == "/" || path_str.chars().any(char::is_control) {
        return Err("executable path must be a non-root absolute Unix path".to_string());
    }

    let mut exec_tokens = Vec::with_capacity(1 + args.len());
    exec_tokens.push(quote_xdg_exec_arg(path_str)?);
    for arg in args {
        exec_tokens.push(quote_xdg_exec_arg(arg)?);
    }
    let escaped_name = escape_xdg_desktop_string(app_name)?;

    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name={escaped_name}\n\
         Comment={escaped_name} launch at login\n\
         Exec={}\n\
         StartupNotify=false\n\
         Terminal=false\n\
         Hidden=false\n\
         X-GNOME-Autostart-enabled=true\n",
        exec_tokens.join(" "),
    ))
}

/// Parses an XDG `.desktop` entry to determine whether autostart is active,
/// respecting `Hidden=true` and `X-GNOME-Autostart-enabled=false` overrides.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn parse_xdg_desktop_enabled(contents: &str) -> bool {
    let mut in_desktop_entry = false;
    let mut saw_desktop_entry = false;
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            if in_desktop_entry {
                saw_desktop_entry = true;
            }
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, val)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        if key == "Hidden" && val.eq_ignore_ascii_case("true") {
            return false;
        }
        if key == "X-GNOME-Autostart-enabled" && val.eq_ignore_ascii_case("false") {
            return false;
        }
    }
    saw_desktop_entry
}

/// Rejects transient macOS Gatekeeper `AppTranslocation` or mounted DMG `/Volumes/` paths.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn validate_macos_autostart_path(app_path: &Path) -> Result<(), String> {
    let text = app_path
        .to_str()
        .ok_or_else(|| "executable path must be valid UTF-8".to_string())?;
    if !text.starts_with('/') || text == "/" || text.chars().any(char::is_control) {
        return Err("application executable path must be absolute".to_string());
    }
    if text.contains("/AppTranslocation/") {
        return Err(
            "Spark is running from a temporary Gatekeeper translocation path (move Spark.app to /Applications first)"
                .to_string(),
        );
    }
    if text.starts_with("/Volumes/") {
        return Err(
            "Spark is running from a mounted disk image (move Spark.app to /Applications first)"
                .to_string(),
        );
    }
    Ok(())
}

/// Builds a macOS `LaunchAgents` plist with `AssociatedBundleIdentifiers` so macOS 13+
/// Login Items associates the agent with `Spark.app` rather than an anonymous binary.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn build_macos_launch_agent_plist(
    label: &str,
    bundle_id: &str,
    app_path: &Path,
    args: &[String],
) -> Result<String, String> {
    if label.trim().is_empty() || label.contains(['/', '\\']) || label.chars().any(char::is_control)
    {
        return Err("invalid LaunchAgent label".to_string());
    }
    if bundle_id.trim().is_empty() || bundle_id.chars().any(char::is_control) {
        return Err("invalid macOS bundle identifier".to_string());
    }
    validate_macos_autostart_path(app_path)?;
    let path_str = app_path
        .to_str()
        .ok_or_else(|| "executable path must be valid UTF-8".to_string())?;

    let mut program_args = String::new();
    program_args.push_str("      <string>");
    program_args.push_str(&escape_plist_xml(path_str)?);
    program_args.push_str("</string>\n");
    for arg in args {
        if arg.chars().any(|ch| matches!(ch, '\0' | '\r' | '\n')) {
            return Err("LaunchAgent argument must not contain NUL, CR, or LF".to_string());
        }
        program_args.push_str("      <string>");
        program_args.push_str(&escape_plist_xml(arg)?);
        program_args.push_str("</string>\n");
    }

    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \x20 <key>Label</key>\n\
         \x20 <string>{}</string>\n\
         \x20 <key>AssociatedBundleIdentifiers</key>\n\
         \x20 <array>\n\
         \x20   <string>{}</string>\n\
         \x20 </array>\n\
         \x20 <key>ProgramArguments</key>\n\
         \x20 <array>\n\
         {program_args}\
         \x20 </array>\n\
         \x20 <key>ProcessType</key>\n\
         \x20 <string>Interactive</string>\n\
         \x20 <key>RunAtLoad</key>\n\
         \x20 <true/>\n\
         </dict>\n\
         </plist>\n",
        escape_plist_xml(label)?,
        escape_plist_xml(bundle_id)?,
    ))
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn escape_plist_xml(value: &str) -> Result<String, String> {
    if value
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\t' | '\n' | '\r'))
    {
        return Err("plist string contains XML-illegal control character".to_string());
    }
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    Ok(out)
}

/// Strips Win32 `\\?\` / `\\?\UNC\` verbatim prefixes and validates a Windows executable path.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn normalize_windows_exe_path(raw: &str) -> Result<String, String> {
    let unquoted = raw
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(raw);
    if unquoted.is_empty()
        || unquoted.contains('"')
        || unquoted.chars().any(|ch| matches!(ch, '\0' | '\r' | '\n'))
    {
        return Err(
            "Windows executable path must not be empty or contain quotes or control characters"
                .to_string(),
        );
    }
    let normalized = if let Some(unc) = unquoted
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| unquoted.strip_prefix(r"\\.\UNC\"))
    {
        format!(r"\\{unc}")
    } else if let Some(drive) = unquoted
        .strip_prefix(r"\\?\")
        .or_else(|| unquoted.strip_prefix(r"\\.\"))
    {
        drive.to_string()
    } else {
        unquoted.to_string()
    };

    if !is_valid_windows_abs_path(&normalized) {
        return Err("Windows executable path must be an absolute drive or UNC path".to_string());
    }
    Ok(normalized)
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn is_valid_windows_abs_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() >= 4
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
        && !matches!(bytes[bytes.len() - 1], b'\\' | b'/')
    {
        return true;
    }
    if let Some(rest) = path.strip_prefix(r"\\") {
        let mut parts = rest.split('\\').filter(|seg| !seg.is_empty());
        let has_server_share_and_file =
            parts.next().is_some() && parts.next().is_some() && parts.next().is_some();
        return has_server_share_and_file && !path.ends_with('\\');
    }
    false
}

/// Formats a Windows `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Run` command line
/// with always-quoted executable path and `CommandLineToArgvW`-compliant argument escaping.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn format_windows_run_command(
    app_path: &str,
    args: &[String],
) -> Result<String, String> {
    let exe = normalize_windows_exe_path(app_path)?;
    let mut cmd = format!("\"{exe}\"");
    for arg in args {
        if arg.chars().any(|ch| matches!(ch, '\0' | '\r' | '\n')) {
            return Err("Windows launch argument must not contain NUL, CR, or LF".to_string());
        }
        cmd.push(' ');
        push_windows_crt_arg(&mut cmd, arg);
    }
    Ok(cmd)
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
fn push_windows_crt_arg(out: &mut String, arg: &str) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
            continue;
        }
        let repeat = if ch == '"' {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        out.extend(std::iter::repeat_n('\\', repeat));
        out.push(ch);
        backslashes = 0;
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
}
