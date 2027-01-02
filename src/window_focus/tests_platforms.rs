use super::frontmost::is_finder_frontmost;
use super::linux::{
    is_wayland_env, merge_linux_identity, normalize_linux_app_id, parse_gdbus_frontmost_tuple,
    parse_xprop_active_window_id, parse_xprop_window_props,
};
use super::paste::{
    INPUT_KEYBOARD, KEYEVENTF_KEYUP, VK_CONTROL, VK_V, WinInput, build_ctrl_v_inputs,
    linux_paste_candidates,
};
use super::windows::{exe_display_name, frontmost_from_win32};

#[test]
fn win32_frontmost_extracts_exe_path_as_bundle_and_stem_as_name() {
    let code_exe = r"C:\Program Files\Microsoft VS Code\Code.exe";
    assert_eq!(exe_display_name(code_exe).as_deref(), Some("Code"));
    assert_eq!(
        exe_display_name(r"C:\Windows\EXPLORER.EXE").as_deref(),
        Some("EXPLORER")
    );
    assert!(exe_display_name("   ").is_none());

    let app = frontmost_from_win32(4242, Some(code_exe), Some("main.rs - Visual Studio Code"))
        .expect("win32 frontmost");
    assert_eq!(app.pid, 4242);
    assert_eq!(app.bundle_id.as_deref(), Some(code_exe));
    assert_eq!(app.name.as_deref(), Some("Code"));

    let fallback = frontmost_from_win32(77, None, Some("Task Manager")).expect("title fallback");
    assert_eq!(fallback.pid, 77);
    assert!(fallback.bundle_id.is_none());
    assert_eq!(fallback.name.as_deref(), Some("Task Manager"));
    assert!(frontmost_from_win32(0, Some(code_exe), None).is_none());
    assert!(frontmost_from_win32(77, None, Some("  ")).is_none());
}

#[test]
fn linux_x11_xprop_and_proc_identity_parsers_cover_active_windows() {
    assert_eq!(
        parse_xprop_active_window_id("_NET_ACTIVE_WINDOW: window id # 0x02a00007, 0x0\n"),
        Some(0x02a0_0007)
    );
    assert!(parse_xprop_active_window_id("_NET_ACTIVE_WINDOW: window id # 0x0\n").is_none());
    assert!(parse_xprop_active_window_id("not found").is_none());

    let props = "\
_NET_WM_PID = 1984\n\
WM_CLASS = \"nautilus\", \"org.gnome.Nautilus\"\n\
_NET_WM_NAME = \"Downloads\"\n\
WM_NAME = \"Fallback\"\n";
    let (pid, class, title) = parse_xprop_window_props(props);
    assert_eq!(pid, Some(1984));
    assert_eq!(class.as_deref(), Some("org.gnome.Nautilus"));
    assert_eq!(title.as_deref(), Some("Downloads"));

    let merged = merge_linux_identity(
        1984,
        class,
        Some("Files".to_owned()),
        Some("nautilus\n"),
        Some("/usr/bin/nautilus"),
    )
    .expect("merged");
    assert_eq!(merged.pid, 1984);
    assert_eq!(merged.bundle_id.as_deref(), Some("org.gnome.Nautilus"));
    assert_eq!(merged.name.as_deref(), Some("Files"));

    let proc_only = merge_linux_identity(302, None, None, Some("kgx"), Some("/usr/bin/kgx"))
        .expect("proc fallback");
    assert_eq!(proc_only.bundle_id.as_deref(), Some("/usr/bin/kgx"));
    assert_eq!(proc_only.name.as_deref(), Some("kgx"));
}

#[test]
fn gnome_wayland_gdbus_tuple_parses_and_handles_locked_down_eval() {
    let tuple = r#"(true, '{"pid":5120,"seq":19,"app_id":"org.gnome.Nautilus.desktop","name":"Files","title":"beta — Files"}')"#;
    let (app, seq, title) = parse_gdbus_frontmost_tuple(tuple).expect("gnome tuple");
    assert_eq!(app.pid, 5120);
    assert_eq!(seq, 19);
    assert_eq!(app.bundle_id.as_deref(), Some("org.gnome.Nautilus"));
    assert_eq!(app.name.as_deref(), Some("Files"));
    assert_eq!(title.as_deref(), Some("beta — Files"));

    let escaped_title = r#"(true, '{"pid":5120,"seq":21,"app_id":"org.gnome.Nautilus.desktop","name":"Files","title":"O\'Brien — Files"}')"#;
    let (_, esc_seq, esc_title) = parse_gdbus_frontmost_tuple(escaped_title).expect("escaped");
    assert_eq!(esc_seq, 21);
    assert_eq!(esc_title.as_deref(), Some("O'Brien — Files"));

    let without_title =
        r#"(true, '{"pid":5120,"seq":19,"app_id":"org.gnome.Console.desktop","name":"Console"}')"#;
    let (_, _, missing_title) = parse_gdbus_frontmost_tuple(without_title).expect("legacy tuple");
    assert!(missing_title.is_none());

    assert!(parse_gdbus_frontmost_tuple("(false, '')").is_none());
    assert!(parse_gdbus_frontmost_tuple("(true, '')").is_none());
    assert_eq!(
        normalize_linux_app_id("org.gnome.Nautilus.desktop").as_deref(),
        Some("org.gnome.Nautilus")
    );
    assert!(is_wayland_env(Some("wayland-0"), None));
    assert!(is_wayland_env(None, Some("wayland")));
    assert!(!is_wayland_env(Some(""), Some("x11")));
}

#[test]
fn file_manager_frontmost_recognizes_explorer_and_nautilus() {
    assert!(is_finder_frontmost(
        Some(r"C:\Windows\explorer.exe"),
        Some("explorer")
    ));
    assert!(is_finder_frontmost(Some("org.gnome.Nautilus"), None));
    assert!(is_finder_frontmost(Some("/usr/bin/nautilus"), None));
    assert!(is_finder_frontmost(None, Some("File Explorer")));
    assert!(is_finder_frontmost(None, Some("Files")));
    assert!(is_finder_frontmost(None, Some("Nautilus")));
    assert!(!is_finder_frontmost(
        Some(r"C:\Program Files\Code.exe"),
        Some("Files")
    ));
}

#[test]
fn paste_input_sequence_matches_win32_abi_and_linux_session_order() {
    if cfg!(target_pointer_width = "64") {
        assert_eq!(std::mem::size_of::<WinInput>(), 40);
    }
    let chord = build_ctrl_v_inputs();
    let expected = [
        (VK_CONTROL, 0),
        (VK_V, 0),
        (VK_V, KEYEVENTF_KEYUP),
        (VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    for (input, (vk, flags)) in chord.iter().zip(expected) {
        assert_eq!(input.input_type, INPUT_KEYBOARD);
        unsafe {
            assert_eq!(input.payload.keybd.vk, vk);
            assert_eq!(input.payload.keybd.flags, flags);
        }
    }
    assert_eq!(
        linux_paste_candidates(true),
        &[
            ("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"][..]),
            ("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"][..]),
            ("xdotool", &["key", "--clearmodifiers", "ctrl+v"][..]),
        ]
    );
    assert_eq!(
        linux_paste_candidates(false),
        &[
            ("xdotool", &["key", "--clearmodifiers", "ctrl+v"][..]),
            ("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"][..]),
            ("ydotool", &["key", "29:1", "47:1", "47:0", "29:0"][..]),
        ]
    );
}
