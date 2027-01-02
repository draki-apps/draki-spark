#![allow(unused_imports)]
use std::ffi::OsString;

use std::fs;

use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::process::Command;

use super::*;

use crate::model::ItemAction;

#[allow(unused_imports)]
use super::tests_support::*;

#[cfg(unix)]
#[test]
fn archive_zip_disambiguates_duplicate_entry_names() {
    if !zip_tools_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("one").join("a.txt");
    let second = dir.path().join("two").join("a.txt");
    touch(&first, b"one");
    touch(&second, b"two");
    let out = dir.path().join("out");
    let outcome = execute_batch_action(
        &[first, second],
        BatchAction::ArchiveZip {
            destination_dir: out,
            archive_name: Some("Dup.zip".to_string()),
        },
    )
    .unwrap();
    let zip = outcome.created_path.unwrap();
    assert_eq!(unzip_entry(&zip, "a.txt"), b"one");
    assert_eq!(unzip_entry(&zip, "a (2).txt"), b"two");
}

#[cfg(unix)]
#[test]
fn zip_fallback_writes_a_real_archive_over_a_reserved_file() {
    if !zip_tools_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().join("stage");
    touch(&staging.join("a.txt"), b"hi");
    touch(&staging.join("-TT"), b"flag-like-entry");
    let dest = dir.path().join("out.zip");
    touch(&dest, b"");
    run_zip(&staging, &dest).unwrap();
    assert_zip(&dest);
    let listing = unzip_list(&dest);
    assert!(listing.contains("a.txt"), "{listing}");
    assert!(listing.contains("-TT"), "{listing}");
}

#[test]
fn archive_argv_builders_terminate_flags_and_resolve_path_binaries() {
    let dest = Path::new("/tmp/archive.zip");
    let names = vec![OsString::from("-TT"), OsString::from("notes.txt")];
    let zip_args = zip_command_args(dest, &names);
    assert_eq!(
        zip_args,
        vec![
            OsString::from("-r"),
            OsString::from("-X"),
            OsString::from("-y"),
            OsString::from("-q"),
            OsString::from("/tmp/archive.zip"),
            OsString::from("--"),
            OsString::from("-TT"),
            OsString::from("notes.txt"),
        ]
    );

    let win_dest = Path::new(r"C:\Temp\Spark Archive.zip");
    let tar_args = windows_tar_zip_args(win_dest, &names);
    assert_eq!(
        tar_args,
        vec![
            OsString::from("-a"),
            OsString::from("-cf"),
            OsString::from(r"C:\Temp\Spark Archive.zip"),
            OsString::from("--"),
            OsString::from("-TT"),
            OsString::from("notes.txt"),
        ]
    );
    assert_eq!(windows_tar_program(None), PathBuf::from("tar.exe"));

    let tmp = tempfile::tempdir().unwrap();
    let custom_bin = tmp.path().join("custom-bin");
    fs::create_dir_all(&custom_bin).unwrap();
    let fake_zip = custom_bin.join(if cfg!(windows) { "zip.exe" } else { "zip" });
    touch(&fake_zip, b"stub");
    assert_eq!(
        resolve_zip_in_path(Some(custom_bin.as_os_str())),
        Some(fake_zip)
    );
}

#[test]
fn copy_to_dir_never_overwrites_files_directories_or_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let dest = dir.path().join("dest");
    touch(&src.join("a.txt"), b"new");
    touch(&src.join("my notes.txt"), b"notes");
    touch(&src.join("pkg").join("nested.txt"), b"nested");
    #[cfg(unix)]
    std::os::unix::fs::symlink("rel-target", src.join("link")).unwrap();
    touch(&dest.join("a.txt"), b"old");
    touch(&dest.join("pkg").join("nested.txt"), b"keep-nested");

    #[cfg(unix)]
    let sources = vec![
        src.join("a.txt"),
        src.join("my notes.txt"),
        src.join("pkg"),
        src.join("link"),
    ];
    #[cfg(not(unix))]
    let sources = vec![src.join("a.txt"), src.join("my notes.txt"), src.join("pkg")];
    let outcome = execute_batch_action(
        &sources,
        BatchAction::CopyToDir {
            destination_dir: dest.clone(),
        },
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("a.txt")).unwrap(), b"old");
    assert_eq!(fs::read(dest.join("my notes.txt")).unwrap(), b"notes");
    assert_eq!(
        fs::read(dest.join("pkg").join("nested.txt")).unwrap(),
        b"keep-nested"
    );
    #[cfg(unix)]
    assert_eq!(
        fs::read_link(dest.join("link")).unwrap(),
        PathBuf::from("rel-target")
    );
    assert_eq!(fs::read(src.join("a.txt")).unwrap(), b"new");
    let toast = outcome.toast.unwrap();
    #[cfg(unix)]
    {
        assert!(toast.contains("Copied 2 files"), "{toast}");
        assert!(toast.contains("skipped 2 existing"), "{toast}");
    }
    #[cfg(not(unix))]
    {
        assert!(toast.contains("Copied 1 file"), "{toast}");
        assert!(toast.contains("skipped 2 existing"), "{toast}");
    }
    assert!(!outcome.should_clear_buffer);

    let fresh = dir.path().join("fresh");
    execute_batch_action(
        &[src.join("pkg")],
        BatchAction::CopyToDir {
            destination_dir: fresh.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read(fresh.join("pkg").join("nested.txt")).unwrap(),
        b"nested"
    );
}

#[test]
fn copy_refuses_to_put_a_directory_inside_itself() {
    let dir = tempfile::tempdir().unwrap();
    let tree = dir.path().join("tree");
    touch(&tree.join("a.txt"), b"a");
    let error = execute_batch_action(
        std::slice::from_ref(&tree),
        BatchAction::CopyToDir {
            destination_dir: tree.clone(),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("into itself"), "{error}");
    assert_eq!(fs::read(tree.join("a.txt")).unwrap(), b"a");
    assert!(!tree.join("tree").exists());
}

#[test]
fn move_to_dir_renames_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src");
    let dest = dir.path().join("dest");
    touch(&src.join("same.txt"), b"new");
    touch(&src.join("fresh.txt"), b"fresh");
    touch(&dest.join("same.txt"), b"old");

    let outcome = execute_batch_action(
        &[src.join("same.txt"), src.join("fresh.txt")],
        BatchAction::MoveToDir {
            destination_dir: dest.clone(),
        },
    )
    .unwrap();
    assert_eq!(fs::read(dest.join("same.txt")).unwrap(), b"old");
    assert_eq!(fs::read(src.join("same.txt")).unwrap(), b"new");
    assert_eq!(fs::read(dest.join("fresh.txt")).unwrap(), b"fresh");
    assert!(!src.join("fresh.txt").exists());
    let toast = outcome.toast.unwrap();
    assert!(toast.contains("Moved 1 file"), "{toast}");
    assert!(toast.contains("skipped 1 existing"), "{toast}");

    let folder = src.join("folder");
    touch(&folder.join("nested.txt"), b"n");
    execute_batch_action(
        std::slice::from_ref(&folder),
        BatchAction::MoveToDir {
            destination_dir: dest.clone(),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read(dest.join("folder").join("nested.txt")).unwrap(),
        b"n"
    );
    assert!(!folder.exists());
}

#[test]
fn move_falls_back_to_copy_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("folder");
    touch(&src.join("n.txt"), b"n");
    let dest_parent = dir.path().join("dest");
    fs::create_dir(&dest_parent).unwrap();
    let moved = move_one_inner(&src, &dest_parent.join("folder"), true).unwrap();
    assert_eq!(moved, TransferEffect::Done);
    assert!(!src.exists());
    assert_eq!(
        fs::read(dest_parent.join("folder").join("n.txt")).unwrap(),
        b"n"
    );

    let src_file = dir.path().join("src.txt");
    touch(&src_file, b"new");
    touch(&dest_parent.join("src.txt"), b"old");
    let skipped = move_one_inner(&src_file, &dest_parent.join("src.txt"), true).unwrap();
    assert_eq!(skipped, TransferEffect::Skipped);
    assert_eq!(fs::read(&src_file).unwrap(), b"new");
    assert_eq!(fs::read(dest_parent.join("src.txt")).unwrap(), b"old");
}
