use std::ffi::OsStr;
use std::io::Cursor;
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use super::frontmost::{FrontmostApp, external_frontmost, is_finder_frontmost};
use super::linux::{
    is_wayland_env, merge_linux_identity, normalize_linux_app_id, parse_gdbus_frontmost_tuple,
    parse_xprop_active_window_id, parse_xprop_window_props,
};
use super::paste::{
    INPUT_KEYBOARD, KEYEVENTF_KEYUP, VK_CONTROL, VK_V, WinInput, build_ctrl_v_inputs,
    linux_paste_candidates,
};
#[cfg(unix)]
use super::subproc::run_bounded_bytes;
use super::subproc::{
    MAX_FOCUS_STDOUT_BYTES, is_known_missing_binary, non_option_arg, path_fingerprint,
    read_bounded_stream, record_missing_binary, run_status_bounded, sanitize_window_text,
};
use super::windows::{exe_display_name, frontmost_from_win32};

#[test]
fn win32_frontmost_extracts_exe_path_as_bundle_and_sanitizes_control_chars() {
    let code_exe = r"C:\Program Files\Microsoft VS Code\Code.exe";
    assert_eq!(exe_display_name(code_exe).as_deref(), Some("Code"));
    assert_eq!(
        exe_display_name(r"C:\Windows\EXPLORER.EXE").as_deref(),
        Some("EXPLORER")
    );
    assert!(exe_display_name("   ").is_none());
    assert!(exe_display_name("C:\\Tools\\bad\x07app.exe").is_none());

    let app = frontmost_from_win32(4242, Some(code_exe), Some("main.rs - Visual Studio Code"))
        .expect("win32 frontmost");
    assert_eq!(app.pid, 4242);
    assert_eq!(app.bundle_id.as_deref(), Some(code_exe));
    assert_eq!(app.name.as_deref(), Some("Code"));

    let fallback =
        frontmost_from_win32(77, None, Some("任务管理器\n\x07子窗口")).expect("title fallback");
    assert_eq!(fallback.pid, 77);
    assert!(fallback.bundle_id.is_none());
    assert_eq!(fallback.name.as_deref(), Some("任务管理器 子窗口"));
    assert!(frontmost_from_win32(0, Some(code_exe), None).is_none());
    assert!(frontmost_from_win32(77, None, Some("  \x07 ")).is_none());
}

#[test]
fn linux_x11_xprop_and_proc_identity_parsers_cover_active_windows_and_option_guards() {
    assert_eq!(
        parse_xprop_active_window_id("_NET_ACTIVE_WINDOW: window id # 0x02a00007, 0x0\n"),
        Some(0x02a0_0007)
    );
    assert!(parse_xprop_active_window_id("_NET_ACTIVE_WINDOW: window id # 0x0\n").is_none());
    assert!(
        parse_xprop_active_window_id("_NET_ACTIVE_WINDOW: window id # 0x100000000\n").is_none()
    );
    assert!(parse_xprop_active_window_id("not found").is_none());

    let props = "\
_NET_WM_PID = 1984\n\
WM_CLASS = \"nautilus\", \"org.gnome.Nautilus\"\n\
_NET_WM_NAME = \"设计 文档\"\n\
WM_NAME = \"Fallback\"\n";
    let (pid, class, title) = parse_xprop_window_props(props);
    assert_eq!(pid, Some(1984));
    assert_eq!(class.as_deref(), Some("org.gnome.Nautilus"));
    assert_eq!(title.as_deref(), Some("设计 文档"));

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

    assert!(normalize_linux_app_id("--evil-flag.desktop").is_none());
    assert!(normalize_linux_app_id("bad\x1bapp").is_none());
    assert!(non_option_arg("-rf").is_none());
    assert_eq!(non_option_arg("gdbus"), Some("gdbus"));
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
fn file_manager_frontmost_and_window_text_sanitization_cover_cjk_and_desktop_ids() {
    assert!(is_finder_frontmost(
        Some(r"C:\Windows\explorer.exe"),
        Some("explorer")
    ));
    assert!(is_finder_frontmost(Some("org.gnome.Nautilus"), None));
    assert!(is_finder_frontmost(
        Some("org.gnome.NautilusDevel.desktop"),
        None
    ));
    assert!(is_finder_frontmost(Some("/usr/bin/nautilus"), None));
    assert!(is_finder_frontmost(None, Some("File Explorer")));
    assert!(is_finder_frontmost(None, Some("  Files  ")));
    assert!(is_finder_frontmost(None, Some("Nautilus")));
    assert!(!is_finder_frontmost(
        Some("com.apple.finder\x07"),
        Some("Finder")
    ));
    assert!(!is_finder_frontmost(
        Some(r"C:\Program Files\Code.exe"),
        Some("Files")
    ));

    let long_cjk = "文".repeat(600);
    let sanitized = sanitize_window_text(&long_cjk).expect("truncated cjk");
    assert_eq!(sanitized.chars().count(), 512);
    assert_eq!(
        sanitize_window_text("  第一行\r\n\t第二行\x1b\x07  ").as_deref(),
        Some("第一行 第二行")
    );

    let noisy = FrontmostApp {
        pid: 88,
        bundle_id: Some("bad\0bundle".to_owned()),
        name: Some("  编辑器\x07  ".to_owned()),
    };
    let filtered = external_frontmost(Some(noisy), 42).expect("sanitized app");
    assert!(filtered.bundle_id.is_none());
    assert_eq!(filtered.name.as_deref(), Some("编辑器"));
}

#[test]
fn paste_input_sequence_matches_win32_abi_and_linux_option_guarded_order() {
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
            (
                "ydotool",
                &["key", "--", "29:1", "47:1", "47:0", "29:0"][..]
            ),
            ("xdotool", &["key", "--clearmodifiers", "--", "ctrl+v"][..]),
        ]
    );
    assert_eq!(
        linux_paste_candidates(false),
        &[
            ("xdotool", &["key", "--clearmodifiers", "--", "ctrl+v"][..]),
            ("wtype", &["-M", "ctrl", "-k", "v", "-m", "ctrl"][..]),
            (
                "ydotool",
                &["key", "--", "29:1", "47:1", "47:0", "29:0"][..]
            ),
        ]
    );
}

#[test]
fn window_focus_subproc_bounds_reads_caches_missing_bins_and_reaps_timeouts() {
    let big = vec![b'x'; MAX_FOCUS_STDOUT_BYTES + 4096];
    let out = read_bounded_stream(Cursor::new(&big), 1024, 2048);
    assert_eq!(out.len(), 1024);

    let fp1 = path_fingerprint(Some(OsStr::new("/usr/bin")));
    let fp2 = path_fingerprint(Some(OsStr::new("/usr/bin:/bin")));
    let missing = "spark-missing-focus-helper-bin-991";
    assert!(!run_status_bounded(missing, &[], Duration::from_millis(40)));
    record_missing_binary(fp1, missing);
    assert!(is_known_missing_binary(fp1, missing));
    assert!(!is_known_missing_binary(fp2, missing));
    assert!(!run_status_bounded(
        "-badflag",
        &[],
        Duration::from_millis(40)
    ));

    #[cfg(unix)]
    {
        let started = Instant::now();
        let hung = run_bounded_bytes(
            "/bin/sh",
            &["-c", "(sleep 2) & sleep 2"],
            Duration::from_millis(60),
            2048,
        );
        assert!(hung.is_none());
        assert!(started.elapsed() < Duration::from_millis(600));
        assert!(run_status_bounded(
            "/bin/sh",
            &["-c", "exit 0"],
            Duration::from_millis(200)
        ));
    }
}
