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

#[test]
fn file_buffer_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<FileBuffer>();
}

#[test]
fn buffer_dedup_toggle_remove_and_preserves_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    touch(&file, b"notes");
    let via_dot = dir.path().join("sub").join("..").join("notes.txt");
    #[cfg(unix)]
    let link = {
        let link = dir.path().join("alias.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        link
    };

    let buffer = FileBuffer::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.add(file.clone()), BufferChange::Added(1));
    assert_eq!(buffer.add(via_dot), BufferChange::AlreadyPresent(1));
    #[cfg(unix)]
    {
        assert_eq!(buffer.add(link.clone()), BufferChange::AlreadyPresent(1));
        assert!(buffer.contains(&link));
    }
    assert_eq!(buffer.paths(), vec![lexical_absolute(&file).unwrap()]);

    let second = dir.path().join("b.txt");
    let third = dir.path().join("c.txt");
    touch(&second, b"b");
    touch(&third, b"c");
    assert_eq!(buffer.add(second.clone()), BufferChange::Added(2));
    assert_eq!(buffer.add(third.clone()), BufferChange::Added(3));
    assert!(buffer.remove(&second));
    assert!(!buffer.contains(&second));
    assert_eq!(
        buffer.paths(),
        vec![
            lexical_absolute(&file).unwrap(),
            lexical_absolute(&third).unwrap()
        ]
    );
    assert_eq!(buffer.toggle(third.clone()), BufferToggle::Removed(1));
    assert_eq!(buffer.toggle(third.clone()), BufferToggle::Added(2));
    assert_eq!(buffer.clear(), 2);
    assert!(buffer.is_empty());
    assert!(!buffer.remove(&file));

    let home = dirs::home_dir().unwrap();
    let tilde = PathBuf::from("~/spark-buffer-does-not-exist");
    assert_eq!(buffer.add(tilde), BufferChange::Added(1));
    assert_eq!(
        buffer.paths(),
        vec![home.join("spark-buffer-does-not-exist")]
    );
    assert_eq!(buffer.add(PathBuf::new()), BufferChange::AlreadyPresent(1));
    assert_eq!(buffer.toggle(PathBuf::new()), BufferToggle::Full(1));
    assert_eq!(buffer.len(), 1);
}

#[test]
fn buffer_enforces_capacity_without_dropping_existing_paths() {
    let dir = tempfile::tempdir().unwrap();
    let buffer = FileBuffer::new();
    for index in 0..MAX_BUFFERED_FILES {
        let change = buffer.add(dir.path().join(format!("f{index}")));
        assert_eq!(change, BufferChange::Added(index + 1));
    }
    assert_eq!(
        buffer.add(dir.path().join("overflow")),
        BufferChange::Full(MAX_BUFFERED_FILES)
    );
    assert_eq!(
        buffer.add(dir.path().join("f0")),
        BufferChange::AlreadyPresent(MAX_BUFFERED_FILES)
    );
    assert_eq!(
        buffer.toggle(dir.path().join("f0")),
        BufferToggle::Removed(MAX_BUFFERED_FILES - 1)
    );
    assert_eq!(
        buffer.toggle(dir.path().join("overflow")),
        BufferToggle::Added(MAX_BUFFERED_FILES)
    );
    assert_eq!(
        buffer.toggle(dir.path().join("another")),
        BufferToggle::Full(MAX_BUFFERED_FILES)
    );
    assert_eq!(buffer.len(), MAX_BUFFERED_FILES);
}

#[test]
fn buffer_prunes_missing_paths_and_broken_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("keep.txt");
    let gone = dir.path().join("gone.txt");
    let later = dir.path().join("later.txt");
    touch(&keep, b"keep");
    touch(&gone, b"gone");
    touch(&later, b"later");

    let buffer = FileBuffer::new();
    for path in [&keep, &gone, &later] {
        assert!(matches!(buffer.add(path.clone()), BufferChange::Added(_)));
    }
    #[cfg(unix)]
    let (linked, broken, other, other_link) = {
        let linked = dir.path().join("linked.txt");
        std::os::unix::fs::symlink(&keep, &linked).unwrap();
        let broken = dir.path().join("broken.txt");
        std::os::unix::fs::symlink("missing-target", &broken).unwrap();
        let other = dir.path().join("other.txt");
        let other_link = dir.path().join("other-link.txt");
        touch(&other, b"other");
        std::os::unix::fs::symlink(&other, &other_link).unwrap();
        assert!(matches!(buffer.add(broken.clone()), BufferChange::Added(_)));
        assert!(matches!(
            buffer.add(other_link.clone()),
            BufferChange::Added(_)
        ));
        // A symlink to a path already queued is the same file, not a second entry.
        assert_eq!(
            buffer.add(linked.clone()),
            BufferChange::AlreadyPresent(buffer.len())
        );
        (linked, broken, other, other_link)
    };
    fs::remove_file(&gone).unwrap();
    assert!(!gone.exists());
    #[cfg(unix)]
    {
        assert_eq!(buffer.prune_missing(), 2);
        assert_eq!(
            buffer.paths(),
            vec![
                lexical_absolute(&keep).unwrap(),
                lexical_absolute(&later).unwrap(),
                lexical_absolute(&other_link).unwrap()
            ]
        );
        assert!(!buffer.contains(&gone));
        assert!(!buffer.contains(&broken));
        assert!(buffer.contains(&linked));
        assert!(buffer.contains(&other));
    }
    #[cfg(not(unix))]
    {
        assert_eq!(buffer.prune_missing(), 1);
        assert_eq!(
            buffer.paths(),
            vec![
                lexical_absolute(&keep).unwrap(),
                lexical_absolute(&later).unwrap()
            ]
        );
        assert!(!buffer.contains(&gone));
    }
    assert_eq!(buffer.prune_missing(), 0);
}

#[test]
fn buffer_add_is_thread_safe_and_capped() {
    let dir = tempfile::tempdir().unwrap();
    let buffer = FileBuffer::new();
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let buffer = &buffer;
            let dir = dir.path();
            scope.spawn(move || {
                for index in 0..20 {
                    let change = buffer.add(dir.join(format!("{thread}-{index}")));
                    assert!(count_of(change) <= MAX_BUFFERED_FILES);
                }
            });
        }
    });
    let mut paths = buffer.paths();
    assert_eq!(paths.len(), MAX_BUFFERED_FILES);
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), MAX_BUFFERED_FILES);
}

#[test]
fn copy_absolute_and_short_paths_join_with_newlines() {
    let home = dirs::home_dir().unwrap();
    let home_path = home.join("Documents").join("notes.txt");
    let outside = PathBuf::from("/tmp/spark file buffer.txt");
    let outcome = execute_batch_action(
        &[home_path.clone(), outside.clone()],
        BatchAction::CopyAbsolutePaths,
    )
    .unwrap();
    let text = outcome.copy_text.unwrap();
    assert_eq!(
        text,
        format!("{}\n{}", home_path.display(), outside.display())
    );
    assert!(!text.ends_with('\n'));
    assert_eq!(outcome.toast.as_deref(), Some("Copied 2 absolute paths"));
    assert!(outcome.created_path.is_none());
    assert!(!outcome.should_clear_buffer);

    let short =
        execute_batch_action(&[home_path, outside.clone()], BatchAction::CopyShortPaths).unwrap();
    assert_eq!(
        short.copy_text.as_deref(),
        Some(&*format!("~/Documents/notes.txt\n{}", outside.display()))
    );
    assert_eq!(short.toast.as_deref(), Some("Copied 2 short paths"));

    let cleared = execute_batch_action(&[], BatchAction::ClearBuffer).unwrap();
    assert!(cleared.should_clear_buffer);
    assert_eq!(
        cleared.toast.as_deref(),
        Some("File buffer is already empty")
    );
}

#[cfg(unix)]
#[test]
fn archive_zip_packs_real_files_and_never_overwrites() {
    if !zip_tools_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("my notes.txt");
    let folder = dir.path().join("folder");
    touch(&notes, b"alpha");
    touch(&folder.join("inner.txt"), b"beta");
    let out = dir.path().join("archives");
    touch(&out.join("Spark Archive.zip"), b"KEEPME");
    let paths = vec![notes, folder];

    let first = execute_batch_action(
        &paths,
        BatchAction::ArchiveZip {
            destination_dir: out.clone(),
            archive_name: None,
        },
    )
    .unwrap();
    let numbered = first.created_path.unwrap();
    assert_eq!(numbered.file_name().unwrap(), "Spark Archive (2).zip");
    assert_eq!(fs::read(out.join("Spark Archive.zip")).unwrap(), b"KEEPME");
    assert_zip(&numbered);
    let listing = unzip_list(&numbered);
    assert!(listing.contains("my notes.txt"), "{listing}");
    assert!(listing.contains("inner.txt"), "{listing}");
    assert_eq!(
        first.toast.as_deref(),
        Some("Compressed 2 files into Spark Archive (2).zip")
    );
    assert!(!first.should_clear_buffer);

    let custom = execute_batch_action(
        &paths,
        BatchAction::ArchiveZip {
            destination_dir: out.clone(),
            archive_name: Some("Report".to_string()),
        },
    )
    .unwrap();
    let report = custom.created_path.unwrap();
    assert_eq!(report.file_name().unwrap(), "Report.zip");
    let report_bytes = fs::read(&report).unwrap();

    let escaped = execute_batch_action(
        &paths,
        BatchAction::ArchiveZip {
            destination_dir: out.clone(),
            archive_name: Some("../Report.zip".to_string()),
        },
    )
    .unwrap();
    let report_two = escaped.created_path.unwrap();
    assert_eq!(report_two.file_name().unwrap(), "Report (2).zip");
    assert_eq!(report_two.parent(), Some(out.as_path()));
    assert_eq!(fs::read(&report).unwrap(), report_bytes);

    let again = execute_batch_action(
        &paths,
        BatchAction::ArchiveZip {
            destination_dir: out.clone(),
            archive_name: None,
        },
    )
    .unwrap();
    assert_eq!(
        again.created_path.unwrap().file_name().unwrap(),
        "Spark Archive (3).zip"
    );
    assert_eq!(fs::read(out.join("Spark Archive.zip")).unwrap(), b"KEEPME");
}
