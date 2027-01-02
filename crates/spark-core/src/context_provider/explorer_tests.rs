use std::cell::Cell;
use std::path::{Path, PathBuf};

use super::super::support::app_ref;
use super::{
    explorer_context_from_output, parse_windows_explorer_path, resolve_explorer_hwnd_target,
    windows_parent_path,
};

#[test]
fn parses_windows_explorer_paths_file_urls_unc_and_rejects_clsids_or_control_chars() {
    assert_eq!(
        parse_windows_explorer_path(r"C:\Work\Spark\Cargo.toml"),
        Some(PathBuf::from(r"C:\Work\Spark\Cargo.toml"))
    );
    assert_eq!(
        parse_windows_explorer_path("file:///C:/Work/My%20Docs/%E8%AF%B4%E6%98%8E.txt"),
        Some(PathBuf::from(r"C:\Work\My Docs\说明.txt"))
    );
    assert_eq!(
        parse_windows_explorer_path(r"\\nas\team\releases\"),
        Some(PathBuf::from(r"\\nas\team\releases"))
    );
    assert_eq!(
        parse_windows_explorer_path("file://nas/team/releases/app.zip"),
        Some(PathBuf::from(r"\\nas\team\releases\app.zip"))
    );
    assert_eq!(
        windows_parent_path(r"C:\notes.txt"),
        Some(PathBuf::from(r"C:\"))
    );
    assert_eq!(windows_parent_path(r"C:\"), None);
    assert_eq!(
        windows_parent_path(r"\\nas\team\releases"),
        Some(PathBuf::from(r"\\nas\team"))
    );
    // Bare UNC server `\\nas` without a share name is NOT a valid parent directory.
    assert_eq!(windows_parent_path(r"\\nas\team"), None);
    assert!(parse_windows_explorer_path(r"\\nas\").is_none());
    assert!(parse_windows_explorer_path("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}").is_none());
    assert!(parse_windows_explorer_path("shell:RecycleBinFolder").is_none());
    assert!(parse_windows_explorer_path("file:///C:/Work/bad%00nul.txt").is_none());
    assert!(parse_windows_explorer_path("file:///C:/Work/bad%1Besc.txt").is_none());
    assert!(parse_windows_explorer_path("C:\\Work\\bad\x07bell.txt").is_none());
}

#[test]
fn explorer_context_resolves_selection_window_url_cjk_spaces_and_desktop_fallback() {
    let app = app_ref(Some(r"C:\Windows\explorer.exe"), Some("File Explorer"));
    let docs = PathBuf::from(r"C:\Work\项目 文档");
    let desktop = PathBuf::from(r"C:\Work\Desktop");
    let report = PathBuf::from(r"C:\Work\项目 文档\季度 报告.pdf");
    let dirs = [docs.clone(), desktop.clone()];
    let files = [report.clone()];
    let exists = |p: &Path| dirs.iter().any(|d| d == p) || files.iter().any(|f| f == p);
    let is_dir = |p: &Path| dirs.iter().any(|d| d == p);

    let with_sel = "---selection---\r\nC:\\Work\\项目 文档\\季度 报告.pdf\r\nC:\\Work\\项目 文档\\季度 报告.pdf\r\n---window---\r\nC:\\Work\\项目 文档\r\n---desktop---\r\nC:\\Work\\Desktop\r\n";
    let ctx = explorer_context_from_output(with_sel, &app, exists, is_dir).expect("selection");
    assert_eq!(ctx.provider_id, "finder");
    assert_eq!(ctx.active_dir.as_deref(), Some(docs.as_path()));
    assert_eq!(ctx.selected_files, vec![report]);

    let url_only = "---selection---\n---window---\nfile:///C:/Work/%E9%A1%B9%E7%9B%AE%20%E6%96%87%E6%A1%A3/\n---desktop---\n";
    let win_ctx = explorer_context_from_output(url_only, &app, exists, is_dir).expect("url");
    assert_eq!(win_ctx.active_dir.as_deref(), Some(docs.as_path()));
    assert!(win_ctx.selected_files.is_empty());

    let clsid_window = "---selection---\n---window---\n::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\n---desktop---\nC:\\Work\\Desktop\n";
    let desk_ctx =
        explorer_context_from_output(clsid_window, &app, exists, is_dir).expect("desktop");
    assert_eq!(desk_ctx.active_dir.as_deref(), Some(desktop.as_path()));
}

#[test]
fn pre_summon_explorer_hwnd_takes_precedence_over_post_summon_foreground_window() {
    let class_of = |hwnd: isize| match hwnd {
        0x30030 => Some("CabinetWClass".to_owned()),
        0x30031 => Some("ExploreWClass".to_owned()),
        0x10010 => Some("WorkerW".to_owned()),
        0x99999 => Some("SparkLauncherWindow".to_owned()),
        _ => None,
    };
    let probe = |pre: Option<isize>, live: isize| {
        let called = Cell::new(false);
        let res = resolve_explorer_hwnd_target(
            pre,
            || {
                called.set(true);
                live
            },
            class_of,
        );
        (res, called.get())
    };
    assert_eq!(
        probe(Some(0x30030), 0x99999),
        ((Some(0x30030), false), false)
    );
    assert_eq!(
        probe(Some(0x30031), 0x99999),
        ((Some(0x30031), false), false)
    );
    assert_eq!(probe(Some(0x10010), 0x99999), ((None, true), false));
    assert_eq!(probe(Some(0xdead), 0x30030), ((None, false), false));
    assert_eq!(probe(Some(0), 0x30030), ((Some(0x30030), false), true));
    assert_eq!(probe(None, 0x99999), ((None, false), true));
}
