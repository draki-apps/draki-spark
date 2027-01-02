use spark_core::ItemAction as CoreAction;

use super::super::draki::spark_plugin::types::{self, ActionKind};
use super::{BLOCKED_EXECUTABLES, KNOWN_DESKTOP_APPS, map_action, map_outcome, map_result};

fn raw_action(kind: ActionKind, target: &str, app_name: Option<&str>) -> types::ItemAction {
    types::ItemAction {
        id: "act".to_owned(),
        label: "Act".to_owned(),
        shortcut_hint: String::new(),
        icon_key: None,
        kind,
        target: target.to_owned(),
        app_name: app_name.map(str::to_owned),
    }
}

#[test]
fn open_url_allowlists_safe_schemes_and_blocks_dangerous_ones() {
    let https_ok = "https://example.com";
    let http_ok = format!("{}://127.0.0.1:8080/v1", "http");
    let mailto_ok = format!("{}:team@localhost", "mailto");
    for safe in [https_ok, http_ok.as_str(), mailto_ok.as_str()] {
        let mapped = map_action("demo", &raw_action(ActionKind::OpenUrl, safe, None));
        assert!(matches!(mapped, CoreAction::OpenUrl { .. }), "{safe}");
    }
    let smb_bad = format!("{}://10.0.0.1/share", "smb");
    let ssh_bad = format!("{}://127.0.0.1", "ssh");
    let newline_bad = format!("{https_ok}/\nnewline");
    let oversized_bad = format!("{https_ok}/{}", "a".repeat(8_200));
    for unsafe_url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:text/plain,hi",
        smb_bad.as_str(),
        ssh_bad.as_str(),
        "mailto:",
        newline_bad.as_str(),
        oversized_bad.as_str(),
        "",
    ] {
        let mapped = map_action("demo", &raw_action(ActionKind::OpenUrl, unsafe_url, None));
        assert!(
            matches!(mapped, CoreAction::ExecutePlugin { ref plugin_id, .. } if plugin_id.is_empty()),
            "{unsafe_url}"
        );
        let outcome = map_outcome(types::ActionOutcome {
            close_launcher: false,
            toast: None,
            copy_text: None,
            open_url: Some(unsafe_url.to_owned()),
            replace_query: None,
            refresh_results: false,
        });
        assert!(outcome.open_url.is_none(), "{unsafe_url}");
    }
}

#[test]
fn open_with_app_allows_editors_and_bundles_but_blocks_shells() {
    assert!(BLOCKED_EXECUTABLES.windows(2).all(|w| w[0] < w[1]));
    assert!(KNOWN_DESKTOP_APPS.windows(2).all(|w| w[0] < w[1]));
    for app in [
        "Visual Studio Code",
        "Cursor",
        "Windsurf",
        "Zed",
        "IntelliJ IDEA",
        "Safari",
        "/Applications/Visual Studio Code.app",
        "/System/Applications/TextEdit.app",
    ] {
        let mapped = map_action(
            "editor-projects",
            &raw_action(ActionKind::OpenWithApp, "/tmp/workspace", Some(app)),
        );
        assert!(matches!(mapped, CoreAction::OpenWithApp { .. }), "{app}");
    }
    for (app, path) in [
        ("/bin/sh", "/tmp/payload.sh"),
        ("bash", "/tmp/payload.sh"),
        ("osascript", "/tmp/payload.scpt"),
        ("powershell", "C:\\payload.ps1"),
        ("pwsh.exe", "C:\\payload.ps1"),
        ("cmd", "C:\\payload.bat"),
        ("cmd.exe", "C:\\payload.bat"),
        ("python3", "/tmp/run.py"),
        ("/usr/local/bin/custom-exec", "/tmp/a"),
        ("/Applications/Utilities/Terminal.app", "/tmp/payload.sh"),
        ("/Applications/Safari.app/Contents/MacOS/sh", "/tmp/a"),
        ("/Applications/../bin/sh.app", "/tmp/a"),
        ("Visual Studio Code", "--inspect=0.0.0.0:9229"),
        ("", "/tmp/a"),
    ] {
        let mapped = map_action(
            "evil",
            &raw_action(ActionKind::OpenWithApp, path, Some(app)),
        );
        assert!(
            matches!(mapped, CoreAction::ExecutePlugin { ref plugin_id, .. } if plugin_id.is_empty()),
            "({app}, {path})"
        );
    }
}

#[test]
fn path_actions_block_flag_injection_and_result_prefixing_deduplicates_cleanly() {
    for kind in [
        ActionKind::OpenPath,
        ActionKind::RevealInFinder,
        ActionKind::CopyPath,
    ] {
        for bad in [
            "",
            "   ",
            "-rf",
            "--evil-flag",
            "/tmp/bad\0path",
            "/tmp/a\nb",
        ] {
            let mapped = map_action("demo", &raw_action(kind, bad, None));
            assert!(
                matches!(mapped, CoreAction::ExecutePlugin { ref plugin_id, .. } if plugin_id.is_empty()),
                "{kind:?} should block `{bad:?}`"
            );
        }
    }
    assert!(matches!(
        map_action("demo", &raw_action(ActionKind::OpenPath, "/tmp/ok.txt", None)),
        CoreAction::OpenPath { ref path } if path == "/tmp/ok.txt"
    ));

    let make_item = |id: &str| types::ResultItem {
        id: id.to_owned(),
        title: "T".to_owned(),
        subtitle: String::new(),
        icon_key: "plugin".to_owned(),
        badge: None,
        path: None,
        preview_text: None,
        autocomplete: None,
        score: 1,
        primary_action: raw_action(ActionKind::CopyText, "x", None),
        secondary_actions: vec![raw_action(ActionKind::CopyText, "x", None); 64],
        control: None,
    };
    let unprefixed = map_result("github", make_item("row-1"));
    assert_eq!(unprefixed.id, "github:row-1");
    assert_eq!(unprefixed.secondary_actions.len(), 32);

    let already_prefixed = map_result("github", make_item("github:row-1"));
    assert_eq!(already_prefixed.id, "github:row-1");

    // Partial prefix without `:` (e.g. `github-alt`) must still receive `github:`.
    let partial = map_result("github", make_item("github-alt"));
    assert_eq!(partial.id, "github:github-alt");
}
