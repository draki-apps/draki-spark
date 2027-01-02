use std::ffi::OsString;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::tests_support::*;
use super::*;

#[test]
fn windows_open_reveal_and_recycle_bin_commands_are_shell_safe() {
    let win_file = Path::new("C:/Work/My Notes & 'Drafts'.txt");
    let (open_prog, open_args) = windows_open_argv(win_file);
    assert_eq!(open_prog, "explorer.exe");
    assert_eq!(
        open_args,
        vec![OsString::from(r"C:\Work\My Notes & 'Drafts'.txt")]
    );

    let (rev_prog, rev_raw) = windows_reveal_raw_arg(win_file);
    assert_eq!(rev_prog, "explorer.exe");
    assert_eq!(
        rev_raw,
        OsString::from(r#"/select,"C:\Work\My Notes & 'Drafts'.txt""#)
    );

    // Comma without spaces must still wrap path in quotes for explorer.exe raw_arg.
    let comma_file = Path::new(r"C:\Docs\a,b.txt");
    let (_, comma_raw) = windows_reveal_raw_arg(comma_file);
    assert_eq!(comma_raw, OsString::from(r#"/select,"C:\Docs\a,b.txt""#));

    let second = PathBuf::from(r"D:\Archive\$(calc).zip");
    let paths = vec![win_file.to_path_buf(), second];
    let (ps_prog, ps_args, envs) = windows_recycle_bin_invocation(&paths);
    assert_eq!(ps_prog, "powershell.exe");
    let joined_args = ps_args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(joined_args.contains("SHFileOperationW"));
    assert!(joined_args.contains("0x0654"));
    assert!(!joined_args.contains("OnlyErrorDialogs"));
    // User paths must be passed via env vars, never interpolated into PowerShell script code
    assert!(!joined_args.contains("Drafts"));
    assert!(!joined_args.contains("calc"));
    assert_eq!(
        envs,
        vec![
            ("SPARK_PATH_COUNT".to_string(), OsString::from("2")),
            (
                "SPARK_PATH_0".to_string(),
                OsString::from(r"C:\Work\My Notes & 'Drafts'.txt")
            ),
            (
                "SPARK_PATH_1".to_string(),
                OsString::from(r"D:\Archive\$(calc).zip")
            ),
        ]
    );

    assert_eq!(resolve_linux_app_command("Visual Studio Code"), "code");
    assert_eq!(resolve_linux_app_command("gedit"), "gedit");
    let win_code = resolve_windows_app_command("Visual Studio Code");
    assert!(
        win_code
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains("code"),
        "{win_code:?}"
    );
}

#[test]
fn linux_gnome_open_show_items_reveal_fallback_and_trash_work_cleanly() {
    let p1 = PathBuf::from("/tmp/spark dir/it's here.txt");
    let p2 = PathBuf::from("/tmp/spark dir/-leading-flag.txt");
    let p3 = PathBuf::from("/var/tmp/third.txt");
    let paths = vec![p1.clone(), p2.clone(), p3.clone()];

    let (gio_open, gio_open_args) = linux_gio_open_argv(&paths);
    assert_eq!(gio_open, "gio");
    assert_eq!(gio_open_args[0], OsString::from("open"));
    assert_eq!(gio_open_args[1], OsString::from("--"));
    assert_eq!(gio_open_args.len(), 5);

    let (gdbus, gdbus_args) = linux_show_items_argv(&paths).unwrap();
    assert_eq!(gdbus, "gdbus");
    let args_str: Vec<String> = gdbus_args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert!(args_str.contains(&"org.freedesktop.FileManager1".to_string()));
    assert!(args_str.contains(&"org.freedesktop.FileManager1.ShowItems".to_string()));
    let array_arg = &args_str[args_str.len() - 2];
    assert!(
        array_arg.contains("file:///tmp/spark%20dir/it%27s%20here.txt"),
        "{array_arg}"
    );
    assert_eq!(args_str.last().unwrap(), "");

    // Parent fallback for xdg-open deduplicates shared parent directory
    assert_eq!(
        linux_reveal_fallback_dirs(&paths),
        vec![PathBuf::from("/tmp/spark dir"), PathBuf::from("/var/tmp")]
    );

    let (gio_trash, gio_trash_args) = linux_trash_argv(&paths);
    assert_eq!(gio_trash, "gio");
    assert_eq!(gio_trash_args[0], OsString::from("trash"));
    assert_eq!(gio_trash_args[1], OsString::from("--"));
    assert_eq!(gio_trash_args.len(), 5);

    let osa_args = macos_trash_osascript_args(std::slice::from_ref(&p1));
    assert_eq!(osa_args[0], OsString::from("-e"));
    assert_eq!(osa_args[2], OsString::from("--"));
    assert_eq!(osa_args[3], p1.as_os_str());
}

#[test]
fn xdg_trash_fallback_moves_files_and_writes_trashinfo_without_overwriting() {
    assert_eq!(format_utc_trash_timestamp(0), "1970-01-01T00:00:00");
    assert_eq!(
        format_utc_trash_timestamp(1_709_210_096),
        "2024-02-29T12:34:56"
    );
    assert_eq!(
        format_utc_trash_timestamp(1_798_848_000),
        "2027-01-02T00:00:00"
    );
    assert_eq!(
        encode_trashinfo_path_bytes("/var/tmp/my docs/100% 笔记\nDeletionDate=1970.txt".as_bytes()),
        "/var/tmp/my%20docs/100%25%20%E7%AC%94%E8%AE%B0%0ADeletionDate%3D1970.txt"
    );

    let tmp = tempfile::tempdir().unwrap();
    let trash_root = tmp.path().join("Trash");
    let one = tmp.path().join("one dir").join("note 100% 草稿.txt");
    let two = tmp.path().join("two dir").join("note 100% 草稿.txt");
    touch(&one, b"first");
    touch(&two, b"second");

    xdg_trash_fallback(&[one.clone(), two.clone()], &trash_root).unwrap();
    assert!(!one.exists());
    assert!(!two.exists());
    assert_eq!(
        fs::read(trash_root.join("files").join("note 100% 草稿.txt")).unwrap(),
        b"first"
    );
    assert_eq!(
        fs::read(trash_root.join("files").join("note 100% 草稿 (2).txt")).unwrap(),
        b"second"
    );
    let info1 =
        fs::read_to_string(trash_root.join("info").join("note 100% 草稿.txt.trashinfo")).unwrap();
    let lines: Vec<&str> = info1.lines().collect();
    assert_eq!(
        lines.len(),
        3,
        "trashinfo must have exact 3 lines: {info1:?}"
    );
    assert_eq!(lines[0], "[Trash Info]");
    let path_val = lines[1].strip_prefix("Path=").expect("Path= line");
    assert!(path_val.starts_with('/'), "{path_val}");
    assert!(
        path_val.ends_with("/one%20dir/note%20100%25%20%E8%8D%89%E7%A8%BF.txt"),
        "{path_val}"
    );
    let del_date = lines[2]
        .strip_prefix("DeletionDate=")
        .expect("DeletionDate= line");
    assert_ne!(del_date, "1970-01-01T00:00:00");
    assert_eq!(del_date.len(), 19, "{del_date}");
    assert_eq!(&del_date[4..5], "-");
    assert_eq!(&del_date[7..8], "-");
    assert_eq!(&del_date[10..11], "T");
    assert_eq!(&del_date[13..14], ":");
    assert_eq!(&del_date[16..17], ":");
    let year: u32 = del_date[0..4].parse().expect("4-digit UTC year");
    assert!(
        year >= 2024,
        "expected real current UTC year, got {del_date}"
    );

    #[cfg(unix)]
    {
        let mut hung = std::process::Command::new("/bin/sleep");
        hung.arg("5");
        let err = output_with_timeout(
            &mut hung,
            std::time::Duration::from_millis(60),
            "Recycle Bin",
        )
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::TimedOut);
    }

    let missing_err =
        execute_batch_action(&[tmp.path().join("nope.txt")], BatchAction::MoveToTrash).unwrap_err();
    assert!(missing_err.to_string().contains("missing"), "{missing_err}");
}

#[test]
fn symlink_exclusive_detects_dir_targets_and_falls_back_on_windows_privilege_error() {
    let tmp = tempfile::tempdir().unwrap();
    let src_dir = tmp.path().join("src");
    let dst_dir = tmp.path().join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let real_file = src_dir.join("hello.txt");
    touch(&real_file, b"file-payload");
    let real_folder = src_dir.join("pkg");
    touch(&real_folder.join("inner.txt"), b"dir-payload");

    // 1. Existing destination is always rejected before invoking symlink creation or fallback.
    let occupied = dst_dir.join("occupied.txt");
    touch(&occupied, b"keep");
    let err = symlink_with_fallback(None, &real_file, &occupied, |_, _, _| {
        panic!("must not call symlink creator when destination exists")
    })
    .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&occupied).unwrap(), b"keep");

    // 2. Simulate Windows ERROR_PRIVILEGE_NOT_HELD (os error 1314) on relative file target.
    let fake_src_link = src_dir.join("hello-link.txt");
    let fallback_file = dst_dir.join("hello-copy.txt");
    let mut observed_file_is_dir = None;
    symlink_with_fallback(
        Some(&fake_src_link),
        Path::new("hello.txt"),
        &fallback_file,
        |_, _, is_dir| {
            observed_file_is_dir = Some(is_dir);
            Err(io::Error::from_raw_os_error(1314))
        },
    )
    .unwrap();
    assert_eq!(observed_file_is_dir, Some(false));
    assert_eq!(fs::read(&fallback_file).unwrap(), b"file-payload");

    // 3. Simulate Windows ERROR_PRIVILEGE_NOT_HELD (os error 1314) on relative directory target.
    let fake_dir_link = src_dir.join("pkg-link");
    let fallback_dir = dst_dir.join("pkg-copy");
    let mut observed_dir_is_dir = None;
    symlink_with_fallback(
        Some(&fake_dir_link),
        Path::new("pkg"),
        &fallback_dir,
        |_, _, is_dir| {
            observed_dir_is_dir = Some(is_dir);
            Err(io::Error::from_raw_os_error(1314))
        },
    )
    .unwrap();
    assert_eq!(observed_dir_is_dir, Some(true));
    assert_eq!(
        fs::read(fallback_dir.join("inner.txt")).unwrap(),
        b"dir-payload"
    );

    // 4. Dangling target with privilege denied surfaces the original OS error cleanly.
    let dangling_err = symlink_with_fallback(
        Some(&fake_src_link),
        Path::new("does-not-exist.txt"),
        &dst_dir.join("dangling"),
        |_, _, _| Err(io::Error::from_raw_os_error(1314)),
    )
    .unwrap_err();
    assert_eq!(dangling_err.raw_os_error(), Some(1314));
}
