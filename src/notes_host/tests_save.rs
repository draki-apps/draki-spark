use std::time::Duration;

use spark_core::notes::{NOTES_DIR_NAME, NotesStore};

use super::save::schedule_debounced_note_save_with_delay;
use super::sync::reset_notes_sync_runtime_for_test;
use super::{active_notes_config_dir, save_note_now};

#[test]
fn synchronous_save_note_now_cancels_in_flight_debounced_timer_preventing_stale_overwrite() {
    let _guard = super::super::launcher_test_guard();
    let config_dir = active_notes_config_dir();
    reset_notes_sync_runtime_for_test();
    let _ = std::fs::remove_dir_all(config_dir.join(NOTES_DIR_NAME));

    let store = NotesStore::new(&config_dir);
    let created = store.create_note(Some("Race Check"), "v0").unwrap();

    let runtime = super::super::install();
    let stale_outcome = runtime.tokio.block_on(async {
        let mut pending = schedule_debounced_note_save_with_delay(
            created.id.clone(),
            "# Race Check\n\n- [ ] Unchecked stale draft\n".to_string(),
            10,
            Duration::from_secs(30),
        );
        tokio::select! {
            biased;
            unexpected = &mut pending => panic!("30s timer must not fire early: {unexpected:?}"),
            () = tokio::task::yield_now() => {}
        }

        // Synchronous flush / checklist toggle writes newer content immediately.
        let (flushed, _) = save_note_now(
            &created.id,
            "# Race Check\n\n- [x] Checked synchronous flush\n",
        )
        .unwrap();
        assert!(flushed.content.contains("- [x] Checked synchronous flush"));

        tokio::time::timeout(Duration::from_secs(2), pending)
            .await
            .expect("save_note_now must cancel pending debounced save immediately")
    });

    assert!(stale_outcome.stale);
    assert_eq!(stale_outcome.generation, 10);
    let final_disk = store.get_note(&created.id).unwrap();
    assert_eq!(
        final_disk.content,
        "# Race Check\n\n- [x] Checked synchronous flush\n"
    );

    reset_notes_sync_runtime_for_test();
    let _ = std::fs::remove_dir_all(config_dir.join(NOTES_DIR_NAME));
}
