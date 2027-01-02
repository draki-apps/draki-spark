#[cfg(unix)]
use std::sync::RwLock;
use std::time::{Duration, Instant};

use super::linux_gnome::{build_gnome_set_frame_script, unquote_gvariant};
use super::linux_x11::{
    format_wmctrl_move_resize_arg, is_valid_x11_decimal_id, parse_wmctrl_lpg,
    parse_xdotool_shell_geometry, parse_xprop_window_props, parse_xprop_workarea,
    xdotool_move_resize_args,
};
#[cfg(unix)]
use super::subprocess::run_cmd_bounded;
use super::subprocess::{CooldownFlag, ToolAvailabilityCache};
use super::windows::{WinRect, compensate_dwm_frame, exe_stem};
use crate::layout::{MAX_SAVED_LAYOUT_FRAMES, WindowPreset, commit_layout_memory, saved_frame};
use crate::types::AxRect;
use crate::{WindowInfo, rank_windows};

#[test]
fn exe_stem_handles_multibyte_utf8_cjk_and_emoji_without_panicking() {
    assert_eq!(exe_stem(r"C:\Apps\微信").as_deref(), Some("微信"));
    assert_eq!(exe_stem(r"C:\Apps\微信.EXE").as_deref(), Some("微信"));
    assert_eq!(
        exe_stem(r"C:\Program Files\应用\🚀Launcher.exe").as_deref(),
        Some("🚀Launcher")
    );
    assert_eq!(exe_stem("/opt/工具/é").as_deref(), Some("é"));
    assert_eq!(exe_stem(".exe").as_deref(), Some(".exe"));
    assert!(exe_stem("").is_none());
    assert!(exe_stem(r"\\\").is_none());
}

#[test]
fn dwm_and_linux_frame_conversions_saturate_extreme_or_non_finite_rects() {
    let huge = WinRect {
        left: i32::MIN + 10,
        top: i32::MIN + 10,
        right: i32::MAX - 10,
        bottom: i32::MAX - 10,
    };
    assert_eq!(huge.width(), i32::MAX);
    assert_eq!(huge.height(), i32::MAX);

    let wild_target = AxRect {
        x: f64::INFINITY,
        y: f64::NAN,
        width: -500.0,
        height: f64::INFINITY,
    };
    let inner = WinRect {
        left: 100,
        top: 100,
        right: 500,
        bottom: 500,
    };
    // Huge outer vs normal inner saturates each DWM border delta to +64 without i32 overflow.
    let compensated = compensate_dwm_frame(wild_target, huge, Some(inner));
    assert_eq!(
        compensated,
        WinRect {
            left: -64,
            top: -64,
            right: 65,
            bottom: 65,
        }
    );

    let finite_extreme = AxRect {
        x: 1e18,
        y: -1e18,
        width: 1e18,
        height: 0.0,
    };
    assert_eq!(
        compensate_dwm_frame(finite_extreme, inner, None),
        WinRect {
            left: 1_000_000,
            top: -1_000_000,
            right: 2_000_000,
            bottom: -999_999,
        }
    );

    let wmctrl_arg = format_wmctrl_move_resize_arg(wild_target);
    assert_eq!(wmctrl_arg, "0,0,0,1,1");

    let js = build_gnome_set_frame_script(42, wild_target);
    assert!(
        js.contains("t.move_resize_frame(true, 0, 0, 1, 1);"),
        "{js}"
    );
}

#[test]
fn xdotool_args_guard_negative_multi_monitor_coords_and_validate_xids() {
    let left_monitor_tile = AxRect {
        x: -1920.0,
        y: -540.0,
        width: 960.0,
        height: 1080.0,
    };
    let (sz, mv) = xdotool_move_resize_args("44040199", left_monitor_tile);
    assert_eq!(sz, ["windowsize", "--", "44040199", "960", "1080"]);
    assert_eq!(mv, ["windowmove", "--", "44040199", "-1920", "-540"]);

    assert!(is_valid_x11_decimal_id("44040199"));
    for invalid in ["", "0", "-1", "--help", "0x2a00007", "12345678901", "12 34"] {
        assert!(
            !is_valid_x11_decimal_id(invalid),
            "must reject non-decimal XID: {invalid}"
        );
    }
}

#[test]
fn x11_and_gnome_parsers_preserve_spaces_escaped_quotes_and_reject_nan() {
    let wmctrl = "\
0x02a00007  0 4242 100 120 1200 800 host   Project   Plan  —  Notes  \n\
0x02a00008  0 4242 NaN 120 1200 800 host Broken NaN\n\
0x02a00009  0 4242 0 0 inf 800 host Broken Inf\n";
    let rows = parse_wmctrl_lpg(wmctrl);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Project   Plan  —  Notes");

    assert!(parse_xprop_workarea("_NET_WORKAREA = 0, NaN, 1920, 1080").is_none());
    assert!(parse_xdotool_shell_geometry("X=0\nY=0\nWIDTH=inf\nHEIGHT=600\n").is_none());

    let props = "WM_CLASS = \"code\", \"Visual \\\"Studio\\\" Code.desktop\"\n_NET_WM_STATE = _NET_WM_STATE_HIDDEN\n";
    let (wm_class, minimized) = parse_xprop_window_props(props);
    assert_eq!(wm_class.as_deref(), Some("Visual \"Studio\" Code"));
    assert!(minimized);

    let missing_props = "WM_CLASS:  not found.\n_NET_WM_STATE = _NET_WM_STATE_FOCUSED\n";
    assert_eq!(parse_xprop_window_props(missing_props), (None, false));

    assert_eq!(
        unquote_gvariant("('Line 1\\nLine 2\\t\\'quoted\\'',)"),
        Some("Line 1\nLine 2\t'quoted'".to_owned())
    );
}

#[test]
fn tool_availability_and_cooldown_caches_expire_deterministically() {
    let t0 = Instant::now();
    let ttl = Duration::from_secs(30);
    let mut cache = ToolAvailabilityCache::new(ttl);

    assert!(!cache.is_absent("wmctrl", t0));
    cache.mark_absent("wmctrl", t0);
    assert!(cache.is_absent("wmctrl", t0 + Duration::from_secs(29)));
    assert!(!cache.is_absent("wmctrl", t0 + Duration::from_secs(30)));

    let cooldown = CooldownFlag::new();
    assert!(!cooldown.is_active(t0));
    cooldown.trip(t0, Duration::from_secs(15));
    assert!(cooldown.is_active(t0 + Duration::from_secs(14)));
    assert!(!cooldown.is_active(t0 + Duration::from_secs(15)));
}

#[cfg(unix)]
#[test]
fn bounded_subprocess_runner_caches_missing_binary_caps_stdout_and_times_out() {
    let cache = RwLock::new(ToolAvailabilityCache::new(Duration::from_secs(30)));
    let missing = "__spark_nonexistent_ax_helper_bin__";
    assert!(run_cmd_bounded(missing, &[], Duration::from_millis(200), 1024, &cache).is_none());
    assert!(
        cache
            .read()
            .expect("tool cache")
            .is_absent(missing, Instant::now())
    );

    // Prove negative cache short-circuits BEFORE spawn by poisoning an existing binary ("sh").
    let poisoned = RwLock::new(ToolAvailabilityCache::new(Duration::from_secs(30)));
    poisoned
        .write()
        .expect("poisoned cache")
        .mark_absent("sh", Instant::now());
    assert!(
        run_cmd_bounded(
            "sh",
            &["-c", "printf 'must-not-spawn'"],
            Duration::from_secs(1),
            64,
            &poisoned,
        )
        .is_none()
    );

    // Exact `max_bytes` (8 == 8) succeeds; `max_bytes - 1` (8 > 7) truncates to None.
    let exact = run_cmd_bounded(
        "sh",
        &["-c", "printf 'hello-ax'"],
        Duration::from_secs(1),
        8,
        &cache,
    );
    assert_eq!(exact.as_deref(), Some("hello-ax"));
    assert!(
        run_cmd_bounded(
            "sh",
            &["-c", "printf 'hello-ax'"],
            Duration::from_secs(1),
            7,
            &cache,
        )
        .is_none()
    );

    // Non-zero exit code returns None even when stdout fits within `max_bytes`.
    assert!(
        run_cmd_bounded(
            "sh",
            &["-c", "printf 'partial'; exit 1"],
            Duration::from_secs(1),
            64,
            &cache,
        )
        .is_none()
    );

    // Oversized stdout past `max_bytes` aborts and returns None rather than allocating unboundedly.
    let flood = run_cmd_bounded(
        "sh",
        &["-c", "dd if=/dev/zero bs=1024 count=32 2>/dev/null"],
        Duration::from_secs(2),
        4096,
        &cache,
    );
    assert!(flood.is_none());

    // Hung command is killed promptly at timeout.
    let started = Instant::now();
    let hung = run_cmd_bounded("sleep", &["5"], Duration::from_millis(40), 1024, &cache);
    assert!(hung.is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn rank_windows_handles_mixed_case_ascii_and_unicode_and_bounds_layout_memory() {
    let rows = vec![
        WindowInfo {
            app_name: "Terminal".into(),
            title: "开发笔记 — Spark".into(),
            pid: 101,
            bundle_id: "com.apple.Terminal".into(),
            window_id: 1,
            ax_index: 0,
            minimized: false,
        },
        WindowInfo {
            app_name: "Visual Studio Code".into(),
            title: "SPARK-CORE — main.rs".into(),
            pid: 102,
            bundle_id: "com.microsoft.VSCode".into(),
            window_id: 2,
            ax_index: 0,
            minimized: false,
        },
    ];
    let prefix_hit = rank_windows(&rows, "spark-core");
    assert_eq!(prefix_hit.len(), 1);
    assert_eq!(prefix_hit[0].window_id, 2);

    let cjk_hit = rank_windows(&rows, "开发笔记");
    assert_eq!(cjk_hit.len(), 1);
    assert_eq!(cjk_hit[0].window_id, 1);

    let both = rank_windows(&rows, "  SPARK ");
    assert_eq!(both.len(), 2);
    assert_eq!(both[0].window_id, 2);
    assert_eq!(both[1].window_id, 1);

    let sample = AxRect {
        x: 0.0,
        y: 0.0,
        width: 500.0,
        height: 400.0,
    };
    let pid_range = 800_000..(800_000 + MAX_SAVED_LAYOUT_FRAMES as i32 + 16);
    struct MemoryCleanup(std::ops::Range<i32>, AxRect);
    impl Drop for MemoryCleanup {
        fn drop(&mut self) {
            for pid in self.0.clone() {
                commit_layout_memory(pid, WindowPreset::Restore, self.1);
            }
        }
    }
    let _cleanup = MemoryCleanup(pid_range.clone(), sample);

    for pid in pid_range.clone() {
        commit_layout_memory(pid, WindowPreset::LeftHalf, sample);
    }
    let kept: Vec<i32> = pid_range
        .filter(|&pid| saved_frame(pid).is_some())
        .collect();
    assert_eq!(kept.len(), MAX_SAVED_LAYOUT_FRAMES);

    let probe_pid = kept[0];
    commit_layout_memory(
        probe_pid,
        WindowPreset::RightHalf,
        AxRect {
            x: 99.0,
            y: 99.0,
            width: 100.0,
            height: 100.0,
        },
    );
    assert_eq!(saved_frame(probe_pid), Some(sample));
    commit_layout_memory(probe_pid, WindowPreset::Restore, sample);
    assert!(saved_frame(probe_pid).is_none());
}
