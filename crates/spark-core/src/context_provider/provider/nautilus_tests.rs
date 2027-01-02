use std::cell::Cell;
use std::path::{Path, PathBuf};

use crate::SummonContext;

use super::super::explorer::resolve_explorer_hwnd_target;
#[cfg(unix)]
use super::super::nautilus::parse_selection_lines;
use super::super::nautilus::{
    NautilusInputs, extract_xprop_title, gio_info_argv, is_valid_x11_hex_id,
    nautilus_context_from_inputs, parse_gdbus_open_locations, parse_gio_info_local_path,
    select_nautilus_window_title, unquote_gvariant_scalar,
};
use super::super::support::app_ref;
use super::FrontmostAppRef;
use super::focus_target::FocusSlotTestGuard;

#[test]
fn parses_nautilus_dbus_gio_and_resolves_selection_title_and_cwd() {
    let gdbus = "(<['file:///var/tmp/alpha', 'file:///var/tmp/O\\'Brien/docs', 'file:///var/tmp/beta%20docs', 'sftp://box/srv']>,)";
    assert_eq!(
        parse_gdbus_open_locations(gdbus),
        vec![
            "file:///var/tmp/alpha",
            "file:///var/tmp/O'Brien/docs",
            "file:///var/tmp/beta%20docs",
            "sftp://box/srv"
        ]
    );
    let double_quoted =
        r#"(<["file:///var/tmp/O'Brien/notes", "file:///var/tmp/\"quoted\"/dir"]>,)"#;
    assert_eq!(
        parse_gdbus_open_locations(double_quoted),
        vec![
            "file:///var/tmp/O'Brien/notes",
            "file:///var/tmp/\"quoted\"/dir"
        ]
    );
    assert_eq!(
        unquote_gvariant_scalar(" 'O\\'Brien — Files' ").as_deref(),
        Some("O'Brien — Files")
    );
    assert_eq!(
        gio_info_argv("-sftp://box/srv"),
        [
            "info",
            "--attributes=standard::display-name,standard::type",
            "--",
            "-sftp://box/srv"
        ]
    );
    assert_eq!(
        parse_gio_info_local_path(
            "type: dir\nlocal path: /run/user/1000/gvfs/sftp:host=box/srv/\n"
        ),
        Some(PathBuf::from("/run/user/1000/gvfs/sftp:host=box/srv"))
    );
    #[cfg(unix)]
    assert_eq!(
        parse_selection_lines(
            "file:///var/tmp/O'Brien/docs/readme.md\nfile:///var/tmp/beta%20docs/a.rs\n/var/tmp/alpha/b.rs\n"
        ),
        vec![
            PathBuf::from("/var/tmp/O'Brien/docs/readme.md"),
            PathBuf::from("/var/tmp/beta docs/a.rs"),
            PathBuf::from("/var/tmp/alpha/b.rs")
        ]
    );

    let app = app_ref(Some("org.gnome.Nautilus"), Some("Files"));
    let home = PathBuf::from("/var/tmp/mock-account");
    let downloads = home.join("Downloads");
    let alpha = PathBuf::from("/opt/work/alpha");
    let beta = PathBuf::from("/opt/work/beta");
    let item = beta.join("Cargo.toml");
    let dirs = [home.clone(), downloads.clone(), alpha.clone(), beta.clone()];
    let exists = |p: &Path| p == item || dirs.iter().any(|d| d == p);
    let is_dir = |p: &Path| dirs.iter().any(|d| d == p);
    let probe = |sel: &[PathBuf], open: &[PathBuf], title: Option<&str>| {
        nautilus_context_from_inputs(
            &app,
            &NautilusInputs {
                selection: sel,
                open_dirs: open,
                window_title: title,
                home_dir: Some(&home),
                proc_cwd: Some(&alpha),
            },
            exists,
            is_dir,
        )
        .expect("nautilus context")
    };

    let sel_ctx = probe(
        std::slice::from_ref(&item),
        &[alpha.clone(), beta.clone()],
        Some("alpha"),
    );
    assert_eq!(sel_ctx.active_dir.as_deref(), Some(beta.as_path()));
    assert_eq!(sel_ctx.selected_files, vec![item.clone()]);
    assert_eq!(
        probe(&[], &[alpha.clone(), beta.clone()], Some("beta — Files"))
            .active_dir
            .as_deref(),
        Some(beta.as_path())
    );
    assert_eq!(
        probe(&[], &[], Some("Downloads - Files"))
            .active_dir
            .as_deref(),
        Some(downloads.as_path())
    );
    assert_eq!(
        probe(&[], &[], Some("Files")).active_dir.as_deref(),
        Some(alpha.as_path())
    );
}

#[test]
fn nautilus_parsers_handle_cjk_spaces_x11_hex_guards_and_reject_control_chars() {
    assert!(is_valid_x11_hex_id("0x02a00007"));
    assert!(is_valid_x11_hex_id("0X1a"));
    assert!(!is_valid_x11_hex_id("0x0"));
    assert!(!is_valid_x11_hex_id("0x00000000"));
    assert!(!is_valid_x11_hex_id("-root"));
    assert!(!is_valid_x11_hex_id("0x123;--bad"));

    let xprop = "WM_NAME = \"Fallback\"\n_NET_WM_NAME = \"\\\"项目 文档\\\" — Files\"\n";
    assert_eq!(
        extract_xprop_title(xprop).as_deref(),
        Some("\"项目 文档\" — Files")
    );
    assert!(extract_xprop_title("_NET_WM_NAME = \"bad\x07title\"\n").is_none());
    assert!(unquote_gvariant_scalar("'bad\x1btitle'").is_none());
    assert!(parse_gio_info_local_path("local path: /var/tmp/bad\x07dir\n").is_none());

    #[cfg(unix)]
    {
        let lines = "file:///var/tmp/%E8%AE%BE%E8%AE%A1%20%E6%96%87%E6%A1%A3/%E8%AF%B4%E6%98%8E.md\nfile:///var/tmp/bad%00nul.md\n/var/tmp/bad\x07bell.md\n";
        assert_eq!(
            parse_selection_lines(lines),
            vec![PathBuf::from("/var/tmp/设计 文档/说明.md")]
        );
    }

    let app = app_ref(Some("org.gnome.Nautilus"), Some("Files"));
    let home = PathBuf::from("/var/tmp/mock-account");
    let cjk_dir = home.join("设计 文档");
    let ctx = nautilus_context_from_inputs(
        &app,
        &NautilusInputs {
            selection: &[],
            open_dirs: std::slice::from_ref(&cjk_dir),
            window_title: Some("设计 文档 — Files"),
            home_dir: Some(&home),
            proc_cwd: None,
        },
        |p| p == cjk_dir,
        |p| p == cjk_dir,
    )
    .expect("cjk nautilus");
    assert_eq!(ctx.active_dir.as_deref(), Some(cjk_dir.as_path()));
}

#[test]
fn pre_summon_captured_window_identity_wins_over_post_summon_foreground_queries() {
    let _slot_guard = FocusSlotTestGuard::acquire();

    SummonContext::remember_focus_target_with_title(
        19,
        Some(5120),
        Some("org.gnome.Nautilus.desktop"),
        Some("beta — Files"),
    );
    let nautilus_app = FrontmostAppRef {
        pid: Some(5120),
        bundle_id: Some("org.gnome.Nautilus".to_owned()),
        name: Some("Files".to_owned()),
    };
    let live_nautilus_called = Cell::new(false);
    let title =
        select_nautilus_window_title(SummonContext::pre_summon_title_for(&nautilus_app), || {
            live_nautilus_called.set(true);
            Some("Spark".to_owned())
        });
    assert_eq!(title.as_deref(), Some("beta — Files"));
    assert!(!live_nautilus_called.get());

    SummonContext::remember_focus_target_with_title(
        19,
        Some(5120),
        Some("org.gnome.Nautilus.desktop"),
        Some("   "),
    );
    let blank_fallback =
        select_nautilus_window_title(SummonContext::pre_summon_title_for(&nautilus_app), || {
            live_nautilus_called.set(true);
            Some("alpha — Files".to_owned())
        });
    assert_eq!(blank_fallback.as_deref(), Some("alpha — Files"));
    assert!(live_nautilus_called.get());

    SummonContext::remember_focus_target_with_title(
        0x44444,
        Some(9999),
        Some("org.gnome.Console.desktop"),
        Some("zsh — Console"),
    );
    live_nautilus_called.set(false);
    let stale_nautilus =
        select_nautilus_window_title(SummonContext::pre_summon_title_for(&nautilus_app), || {
            live_nautilus_called.set(true);
            Some("Downloads — Files".to_owned())
        });
    assert_eq!(stale_nautilus.as_deref(), Some("Downloads — Files"));
    assert!(live_nautilus_called.get());

    let explorer_app = FrontmostAppRef {
        pid: Some(2400),
        bundle_id: Some(r"C:\Windows\explorer.exe".to_owned()),
        name: Some("explorer".to_owned()),
    };
    let class_of = |hwnd: isize| match hwnd {
        0x30030 => Some("CabinetWClass".to_owned()),
        0x44444 => Some("CabinetWClass".to_owned()),
        0x99999 => Some("SparkLauncherWindow".to_owned()),
        _ => None,
    };
    let stale_explorer_called = Cell::new(false);
    let stale_pre_hwnd = SummonContext::pre_summon_hwnd_for(&explorer_app).map(|h| h as isize);
    assert_eq!(stale_pre_hwnd, None);
    let (stale_hwnd, stale_desktop) = resolve_explorer_hwnd_target(
        stale_pre_hwnd,
        || {
            stale_explorer_called.set(true);
            0x99999
        },
        class_of,
    );
    assert_eq!(stale_hwnd, None);
    assert!(!stale_desktop);
    assert!(stale_explorer_called.get());

    SummonContext::remember_focus_target_with_title(
        0x30030,
        Some(2400),
        Some(r"C:\Windows\explorer.exe"),
        Some("Docs"),
    );
    let live_explorer_called = Cell::new(false);
    let pre_hwnd = SummonContext::pre_summon_hwnd_for(&explorer_app).map(|h| h as isize);
    let (target_hwnd, is_desktop) = resolve_explorer_hwnd_target(
        pre_hwnd,
        || {
            live_explorer_called.set(true);
            0x99999
        },
        class_of,
    );
    assert_eq!(target_hwnd, Some(0x30030));
    assert!(!is_desktop);
    assert!(!live_explorer_called.get());
}
