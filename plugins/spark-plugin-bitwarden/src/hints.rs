//! Actionable setup, unlock, and GUI `BW_SESSION` guidance rows for Bitwarden CLI.

use spark_plugin_guest::{ActionKind, ResultItem, action_copy, item_action};

pub(super) fn classify_cli_failure(err: &str, os: &str) -> ResultItem {
    if mentions_missing_session(err) {
        missing_session_hint(os)
    } else if mentions_unauthenticated(err) {
        login_hint()
    } else {
        install_cli_hint(os)
    }
}

pub(super) fn mentions_missing_session(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let has_locked_or_env = lower
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .any(|word| matches!(word, "locked" | "bw_session"));
    has_locked_or_env || lower.contains("session key") || lower.contains("master password")
}

pub(super) fn mentions_unauthenticated(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("unauthenticated") || lower.contains("not logged in")
}

fn session_export_command(os: &str) -> &'static str {
    match os.trim().to_ascii_lowercase().as_str() {
        "windows" | "win32" | "win" => "for /f %i in ('bw unlock --raw') do setx BW_SESSION %i",
        "linux" => "systemctl --user set-environment BW_SESSION=\"$(bw unlock --raw)\"",
        _ => "launchctl setenv BW_SESSION \"$(bw unlock --raw)\"",
    }
}

pub(super) fn missing_session_hint(os: &str) -> ResultItem {
    let cmd = session_export_command(os);
    let preview = format!(
        "Bitwarden Vault is locked or BW_SESSION is missing from the GUI environment.\n\n\
         Desktop apps launched outside a terminal do not inherit shell exports.\n\
         1. Press Enter to copy the unlock & GUI session command:\n   {cmd}\n\
         2. Run it in your terminal and enter your master password.\n\
         3. Restart Spark so it inherits BW_SESSION."
    );
    ResultItem {
        id: "bitwarden:guide:missing-session".into(),
        title: "Bitwarden Vault Locked — Export BW_SESSION for GUI".into(),
        subtitle: format!("BW_SESSION missing · Press ↩ to copy: {cmd}"),
        icon_key: "key".into(),
        badge: Some("Setup".into()),
        path: None,
        preview_text: Some(preview),
        autocomplete: None,
        score: 10,
        primary_action: action_copy("copy-session-cmd", cmd),
        secondary_actions: vec![item_action(
            "copy-unlock-raw",
            "Copy bw unlock --raw",
            "⌘C",
            ActionKind::CopyText,
            "bw unlock --raw",
        )],
        control: None,
    }
}

pub(super) fn login_hint() -> ResultItem {
    ResultItem {
        id: "bitwarden:guide:login".into(),
        title: "Bitwarden Not Logged In — Run bw login".into(),
        subtitle: "Press ↩ to copy `bw login`, then export BW_SESSION for GUI apps".into(),
        icon_key: "key".into(),
        badge: Some("Setup".into()),
        path: None,
        preview_text: Some(
            "1. Run `bw login` in your terminal.\n\
             2. Export BW_SESSION to your desktop session (e.g. `launchctl setenv BW_SESSION \"$(bw unlock --raw)\"`)."
                .into(),
        ),
        autocomplete: None,
        score: 10,
        primary_action: action_copy("copy-login-cmd", "bw login"),
        secondary_actions: Vec::new(),
        control: None,
    }
}

pub(super) fn install_cli_hint(os: &str) -> ResultItem {
    let install_cmd = match os.trim().to_ascii_lowercase().as_str() {
        "windows" | "win32" | "win" => "winget install Bitwarden.CLI",
        "linux" => "npm install -g @bitwarden/cli",
        _ => "brew install bitwarden-cli",
    };
    ResultItem {
        id: "bitwarden:guide:install".into(),
        title: format!("Bitwarden CLI Not Found — {install_cmd}"),
        subtitle: format!("Press ↩ to copy `{install_cmd}`"),
        icon_key: "key".into(),
        badge: Some("Setup".into()),
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 10,
        primary_action: action_copy("copy-install-cmd", install_cmd),
        secondary_actions: Vec::new(),
        control: None,
    }
}
