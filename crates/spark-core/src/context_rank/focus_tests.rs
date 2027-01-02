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
        "RichEdit50W",
        "RichEditD2DPT",
        "Scintilla",
    ] {
        assert!(is_text_input_role(role), "{role}");
    }
    for role in [
        "",
        "AXStaticText",
        "AXButton",
        "AXWindow",
        "button",
        "日历按钮",
        "AXVeryLongNonMatchingAccessibilityRoleIdentifierExceedingStackBuffer",
    ] {
        assert!(!is_text_input_role(role), "{role}");
    }
    let focused = parse_focus_output("Notes\nAXTextField\n");
    assert!(focused.focused_in_text_input);
    assert_eq!(focused.frontmost_app.as_deref(), Some("Notes"));
    assert!(!parse_focus_output("Finder\nAXWindow\n").focused_in_text_input);
    assert_eq!(parse_focus_output("   \n"), SummonContext::default());
    assert_eq!(
        parse_focus_output("bad\x07app\nAXTextField\n").frontmost_app,
        None
    );
    let ctx: SummonContext =
        serde_json::from_str(r#"{"focused_in_text_input":true,"frontmost_app":"Notes"}"#)
            .expect("json");
    assert!(ctx.focused_in_text_input && ctx.pin_path.is_none());
    assert_eq!(
        format_x11_window_hex(0x02a0_0007).as_deref(),
        Some("0x02a00007")
    );
    assert!(format_x11_window_hex(0).is_none());
    assert!(format_x11_window_hex(u64::from(u32::MAX) + 1).is_none());
    let wmctrl = "0x01200003 -1 1000 host Desktop\n0x0340000a 0 4242 host Editor\n0xbad--opt 0 9999 host Bad\n";
    assert_eq!(
        parse_wmctrl_window_for_pid(wmctrl, 4242).as_deref(),
        Some("0x0340000a")
    );
    assert!(parse_wmctrl_window_for_pid(wmctrl, 1000).is_none());
    assert!(parse_wmctrl_window_for_pid(wmctrl, 9999).is_none());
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
    assert!(freedesktop_dbus_app_path("-org.evil.App").is_none());
}

#[tokio::test]
async fn focus_probe_resolves_output_and_falls_back_on_error_or_timeout() {
    let ok_ctx = run_focus_probe(async { Ok(parse_focus_output("Notes\nAXTextField\n")) }).await;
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
    let timed_out = run_focus_probe(std::future::pending::<std::io::Result<SummonContext>>()).await;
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
fn focus_target_snapshot_matches_pid_or_app_id_and_rejects_stale_or_control_char_apps() {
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
        Some("bad\x07title"),
    );
    assert_eq!(SummonContext::pre_summon_hwnd_for(&x11_no_pid), None);
    assert_eq!(SummonContext::pre_summon_title_for(&x11_no_pid), None);
}
