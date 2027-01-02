use std::fs;
use std::path::PathBuf;

use super::tests_support::touch;
use super::*;

#[test]
fn rejects_interior_nul_paths_recovers_poisoned_lock_and_deduplicates_batch_inputs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let buffer = FileBuffer::new();

    let nul_path = PathBuf::from("/tmp/spark-bad\0name.txt");
    assert_eq!(
        buffer.add(nul_path.clone()),
        BufferChange::AlreadyPresent(0)
    );
    assert_eq!(buffer.toggle(nul_path.clone()), BufferToggle::Full(0));
    assert!(!buffer.remove(&nul_path));
    assert!(!buffer.contains(&nul_path));
    assert!(
        execute_batch_action(&[nul_path], BatchAction::MoveToTrash)
            .unwrap_err()
            .to_string()
            .contains("NUL")
    );

    // Poisoned mutex recovers cleanly without panicking.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = buffer.entries.lock().unwrap();
        panic!("simulate poisoned FileBuffer mutex");
    }));
    let a = dir.path().join("alpha.txt");
    touch(&a, b"alpha");
    assert_eq!(buffer.add(a.clone()), BufferChange::Added(1));

    // Windows-style `~\` tilde prefix normalizes identically to `~/`.
    if let Some(home) = dirs::home_dir() {
        let buf2 = FileBuffer::new();
        assert_eq!(
            buf2.add(PathBuf::from("~\\spark-buffer-win-tilde")),
            BufferChange::Added(1)
        );
        assert_eq!(
            buf2.add(PathBuf::from("~/spark-buffer-win-tilde")),
            BufferChange::AlreadyPresent(1)
        );
        assert_eq!(buf2.paths(), vec![home.join("spark-buffer-win-tilde")]);
    }

    // Duplicate lexical/relative aliases passed directly to MoveToDir succeed once without
    // failing on the second alias after the first moved the file.
    let alias = dir.path().join("nested").join("..").join("alpha.txt");
    let out_dir = dir.path().join("moved_out");
    let outcome = execute_batch_action(
        &[a.clone(), alias],
        BatchAction::MoveToDir {
            destination_dir: out_dir.clone(),
        },
    )
    .expect("deduplicated MoveToDir");
    assert!(!a.exists());
    assert_eq!(fs::read(out_dir.join("alpha.txt")).unwrap(), b"alpha");
    assert_eq!(outcome.toast.as_deref(), Some("Moved 1 file"));
}
