use spark_plugin_sdk::macos_ax::AxCallError;

use super::linux_gnome::{
    GnomeEvalState, build_gnome_set_frame_script, extract_gdbus_eval_payload,
    parse_gnome_monitors_json, parse_gnome_rect_json, parse_gnome_windows_json,
    wayland_degradation_error,
};
use super::linux_x11::{
    format_wmctrl_move_resize_arg, parse_wmctrl_lpg, parse_xdotool_shell_geometry,
    parse_xprop_workarea, parse_xrandr_monitors, rows_to_window_infos,
};
use super::windows::{
    WS_CHILD, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WinRect, compensate_dwm_frame,
    display_info_from_monitor, is_win32_shell_class, should_list_win32_window,
    visible_ax_from_win_rects,
};
use crate::layout::{WindowPreset, compute_preset_rect, visible_frame_to_ax_rect};
use crate::types::AxRect;

#[test]
fn win32_window_filter_excludes_cloaked_toolwindows_and_shell_chrome() {
    assert!(should_list_win32_window(true, 0, 0, 0, false));
    assert!(!should_list_win32_window(false, 0, 0, 0, false));
    // Cloaked UWP / other-virtual-desktop windows must be dropped.
    assert!(!should_list_win32_window(true, 2, 0, 0, false));
    assert!(!should_list_win32_window(true, 0, WS_CHILD, 0, false));
    assert!(!should_list_win32_window(
        true,
        0,
        0,
        WS_EX_TOOLWINDOW,
        false
    ));
    assert!(!should_list_win32_window(
        true,
        0,
        0,
        WS_EX_NOACTIVATE,
        false
    ));
    assert!(!should_list_win32_window(true, 0, 0, 0, true));
    // Explicit WS_EX_APPWINDOW overrides toolwindow and owner flags.
    assert!(should_list_win32_window(
        true,
        0,
        0,
        WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
        true
    ));

    assert!(is_win32_shell_class("Progman"));
    assert!(is_win32_shell_class("Shell_TrayWnd"));
    assert!(!is_win32_shell_class("Chrome_WidgetWin_1"));
}

#[test]
fn dwm_extended_frame_compensation_tiles_left_and_right_halves_without_gaps() {
    // Monitor rcWork on 1920x1080 with 40px bottom taskbar: 1920x1040.
    let work = WinRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    let monitor = WinRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let disp = display_info_from_monitor(1, monitor, work, true, 1080.0).expect("primary");
    assert_eq!(
        disp.visible_ax,
        AxRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        }
    );
    assert_eq!(
        visible_frame_to_ax_rect(1080.0, disp.visible_frame),
        disp.visible_ax
    );

    // Win10/11 standard resizable window has 7px invisible left/right/bottom resize border.
    let outer = WinRect {
        left: 93,
        top: 100,
        right: 907,
        bottom: 707,
    };
    let extended = WinRect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    let current = visible_ax_from_win_rects(outer, Some(extended)).unwrap();
    assert_eq!(
        current,
        AxRect {
            x: 100.0,
            y: 100.0,
            width: 800.0,
            height: 600.0,
        }
    );

    let left_half = compute_preset_rect(
        WindowPreset::LeftHalf,
        current,
        disp.visible_ax,
        &[disp.visible_ax],
    );
    let right_half = compute_preset_rect(
        WindowPreset::RightHalf,
        current,
        disp.visible_ax,
        &[disp.visible_ax],
    );
    let left_pos = compensate_dwm_frame(left_half, outer, Some(extended));
    let right_pos = compensate_dwm_frame(right_half, outer, Some(extended));

    // SetWindowPos outer coords expand by (-7, 0, +7, +7), so visible frames land at [0..960] and [960..1920]!
    assert_eq!(
        left_pos,
        WinRect {
            left: -7,
            top: 0,
            right: 967,
            bottom: 1047,
        }
    );
    assert_eq!(
        right_pos,
        WinRect {
            left: 953,
            top: 0,
            right: 1927,
            bottom: 1047,
        }
    );
    let left_visible_right = left_pos.right - 7;
    let right_visible_left = right_pos.left + 7;
    assert_eq!(left_visible_right, 960);
    assert_eq!(right_visible_left, 960);
    assert_eq!(left_pos.bottom - 7, 1040);

    // Fallback without DWM extended bounds passes target directly.
    let raw_pos = compensate_dwm_frame(left_half, outer, None);
    assert_eq!(
        raw_pos,
        WinRect {
            left: 0,
            top: 0,
            right: 960,
            bottom: 1040,
        }
    );
}

#[test]
fn x11_xrandr_workarea_wmctrl_and_xdotool_parsers_handle_multi_head_tiling() {
    let xrandr = "\
Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767\n\
DP-1 connected primary 2560x1440+0+0 (normal left inverted right) 597mm x 336mm\n\
HDMI-1 connected 1920x1080+2560+0 (normal left inverted right) 527mm x 296mm\n\
DP-2 disconnected (normal left inverted right)\n";
    let workarea = parse_xprop_workarea("_NET_WORKAREA = 0, 32, 2560, 1408, 0, 32, 2560, 1408\n");
    assert_eq!(
        workarea,
        Some(AxRect {
            x: 0.0,
            y: 32.0,
            width: 2560.0,
            height: 1408.0,
        })
    );
    let screens = parse_xrandr_monitors(xrandr, workarea);
    assert_eq!(screens.len(), 2);
    assert!(screens[0].primary);
    assert_eq!(
        screens[0].visible_ax,
        AxRect {
            x: 0.0,
            y: 32.0,
            width: 2560.0,
            height: 1408.0,
        }
    );
    assert_eq!(
        screens[1].visible_ax,
        AxRect {
            x: 2560.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        }
    );

    let wmctrl = "\
0x01000003 -1 1100 0 0 2560 32 workstation Top Panel\n\
0x02a00007  0 4242 100 120 1200 800 workstation main.rs — Code\n\
0x03000010  0 9999 0 0 800 600 workstation Spark\n";
    let rows = parse_wmctrl_lpg(wmctrl);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].window_id, 0x02a0_0007);
    assert_eq!(rows[0].pid, 4242);
    let infos = rows_to_window_infos(&rows, 9999, &["spark"], |pid, _| {
        if pid == 4242 {
            ("Code".into(), "code".into(), false)
        } else {
            ("Spark".into(), "spark".into(), false)
        }
    });
    assert_eq!(infos.len(), 1);
    assert_eq!(infos[0].app_name, "Code");
    assert_eq!(infos[0].title, "main.rs — Code");

    let xdo = "WINDOW=44040199\nX=40\nY=64\nWIDTH=1280\nHEIGHT=720\nSCREEN=0\n";
    assert_eq!(
        parse_xdotool_shell_geometry(xdo),
        Some(AxRect {
            x: 40.0,
            y: 64.0,
            width: 1280.0,
            height: 720.0,
        })
    );
    let third = compute_preset_rect(
        WindowPreset::CenterThird,
        rows[0].rect,
        screens[0].visible_ax,
        &[screens[0].visible_ax],
    );
    assert_eq!(format_wmctrl_move_resize_arg(third), "0,853,32,853,1408");
}

#[test]
fn gnome_shell_dbus_parsers_and_locked_down_wayland_degradation_are_honest() {
    assert_eq!(
        extract_gdbus_eval_payload("(false, '')"),
        Err(GnomeEvalState::LockedDown)
    );
    let err = wayland_degradation_error("window tiling");
    assert!(matches!(err, AxCallError::Failed(ref msg) if msg.contains("GNOME Wayland")));

    let win_tuple = r#"(true, '[{"id":11,"pid":501,"title":"Cargo.toml","wm_class":"Code","app_name":"Visual Studio Code","app_id":"code.desktop","minimized":false},{"id":12,"pid":777,"title":"Spark","wm_class":"spark","app_name":"Spark","app_id":"dev.draki.spark.desktop","minimized":false}]')"#;
    let payload = extract_gdbus_eval_payload(win_tuple).expect("eval payload");
    let windows = parse_gnome_windows_json(&payload, 777, &["spark"]);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].window_id, 11);
    assert_eq!(windows[0].bundle_id, "code");
    assert_eq!(windows[0].app_name, "Visual Studio Code");

    let mon_json = r#"[{"id":1,"primary":true,"scale":2.0,"x":0,"y":0,"width":1920,"height":1080,"work_x":0,"work_y":32,"work_w":1920,"work_h":1048}]"#;
    let monitors = parse_gnome_monitors_json(mon_json);
    assert_eq!(monitors.len(), 1);
    assert_eq!(monitors[0].scale, 2.0);
    assert_eq!(
        monitors[0].visible_ax,
        AxRect {
            x: 0.0,
            y: 32.0,
            width: 1920.0,
            height: 1048.0,
        }
    );
    assert_eq!(
        parse_gnome_rect_json(r#"{"x":24,"y":48,"width":900,"height":700}"#),
        Some(AxRect {
            x: 24.0,
            y: 48.0,
            width: 900.0,
            height: 700.0,
        })
    );
    assert!(parse_gnome_rect_json(r#"{"x":0,"y":0,"width":0,"height":50}"#).is_none());
}

#[test]
fn gnome_set_frame_script_supports_gnome_49_and_legacy_unmaximize_apis() {
    let assert_balanced_iife = |js: &str| {
        assert!(js.starts_with("(() => {") && js.ends_with("})()"), "{js}");
        assert_eq!(
            js.bytes().filter(|b| *b == b'(').count(),
            js.bytes().filter(|b| *b == b')').count(),
            "unbalanced parens: {js}"
        );
        assert_eq!(
            js.bytes().filter(|b| *b == b'{').count(),
            js.bytes().filter(|b| *b == b'}').count(),
            "unbalanced braces: {js}"
        );
    };

    let script = build_gnome_set_frame_script(
        4242,
        AxRect {
            x: 10.4,
            y: 20.6,
            width: 959.7,
            height: 1039.8,
        },
    );
    assert_balanced_iife(&script);
    assert!(script.contains("get_pid() === 4242"), "{script}");
    assert!(
        script.contains("typeof t.is_maximized === 'function' ? t.is_maximized()"),
        "{script}"
    );
    assert!(
        script.contains("typeof t.get_maximized === 'function' && t.get_maximized() !== 0"),
        "{script}"
    );

    let pos_miss = script.find("if (!t) return 'miss';").expect("miss");
    let pos_unmin = script
        .find("if (t.minimized) t.unminimize();")
        .expect("unmin");
    let pos_unmax = script
        .find("if (typeof t.is_maximized === 'function') t.unmaximize(); else t.unmaximize(3);")
        .expect("dual-ABI unmaximize");
    let pos_move = script
        .find("t.move_resize_frame(true, 10, 21, 960, 1040);")
        .expect("rounded move_resize_frame");
    let pos_ok = script.find("return 'ok';").expect("ok");
    assert!(
        pos_miss < pos_unmin && pos_unmin < pos_unmax && pos_unmax < pos_move && pos_move < pos_ok,
        "Mutter requires unminimize/unmaximize before move_resize_frame: {script}"
    );

    let clamped = build_gnome_set_frame_script(
        99,
        AxRect {
            x: -3.2,
            y: 0.0,
            width: 0.0,
            height: -12.0,
        },
    );
    assert_balanced_iife(&clamped);
    assert!(
        clamped.contains("t.move_resize_frame(true, -3, 0, 1, 1);"),
        "{clamped}"
    );
}
