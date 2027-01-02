use std::path::PathBuf;
use std::time::Duration;

use spark_core::notes::{NoteDocument, NotesStore};

use super::active_notes_config_dir;
use super::sync::{
    NotesSyncSnapshot, cancel_save_token, current_notes_sync_snapshot, notify_notes_mutated,
    notify_notes_mutated_in, supersede_save_token,
};

/// 300ms quiet-typing debounce before persisting Markdown edits to `$CONFIG/notes/<id>`.
pub const NOTES_AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(300);

pub type NotesSaveFuture = super::super::BoxedFuture<NotesSaveOutcome>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesSaveOutcome {
    pub generation: u64,
    pub stale: bool,
    pub ok: bool,
    pub note_id: String,
    pub modified_ms: i64,
    pub error: String,
    pub sync: NotesSyncSnapshot,
}

impl NotesSaveOutcome {
    pub fn stale(generation: u64) -> Self {
        Self {
            generation,
            stale: true,
            ok: true,
            note_id: String::new(),
            modified_ms: 0,
            error: String::new(),
            sync: current_notes_sync_snapshot(),
        }
    }
}

/// Synchronously writes `content` to `$CONFIG/notes/<id>`, canceling any older in-flight
/// 300ms debounced timer first so stale background drafts can never overwrite newer writes.
pub fn save_note_now(id: &str, content: &str) -> anyhow::Result<(NoteDocument, NotesSyncSnapshot)> {
    cancel_save_token();
    let dir = active_notes_config_dir();
    let doc = NotesStore::new(&dir).save_note(id, content)?;
    let snapshot = notify_notes_mutated();
    Ok((doc, snapshot))
}

/// Schedules a 300ms debounced save that coalesces rapid typing before writing to `NotesStore`.
pub fn schedule_debounced_note_save_async(
    id: String,
    content: String,
    generation: u64,
) -> NotesSaveFuture {
    schedule_debounced_note_save_with_delay(id, content, generation, NOTES_AUTOSAVE_DEBOUNCE)
}

pub(crate) fn schedule_debounced_note_save_with_delay(
    id: String,
    content: String,
    generation: u64,
    delay: Duration,
) -> NotesSaveFuture {
    let runtime = super::super::install();
    let dir = active_notes_config_dir();
    let cancel = supersede_save_token(&runtime.scope.token());

    Box::pin(async move {
        let joined = runtime.tokio.spawn(async move {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => NotesSaveOutcome::stale(generation),
                outcome = perform_debounced_note_write(dir, id, content, generation, delay) => outcome,
            }
        });
        joined
            .await
            .unwrap_or_else(|_| NotesSaveOutcome::stale(generation))
    })
}

async fn perform_debounced_note_write(
    dir: PathBuf,
    id: String,
    content: String,
    generation: u64,
    delay: Duration,
) -> NotesSaveOutcome {
    if !delay.is_zero() {
        tokio::time::sleep(delay).await;
    }
    let save_dir = dir.clone();
    let note_id = id.clone();
    let write_res = tokio::task::spawn_blocking(move || {
        NotesStore::new(&save_dir).save_note(&note_id, &content)
    })
    .await;

    match write_res {
        Ok(Ok(doc)) => NotesSaveOutcome {
            generation,
            stale: false,
            ok: true,
            note_id: doc.id,
            modified_ms: doc.modified_ms,
            error: String::new(),
            sync: notify_notes_mutated_in(&dir),
        },
        Ok(Err(err)) => NotesSaveOutcome {
            generation,
            stale: false,
            ok: false,
            note_id: id,
            modified_ms: 0,
            error: format!("{err:#}"),
            sync: current_notes_sync_snapshot(),
        },
        Err(err) => NotesSaveOutcome {
            generation,
            stale: false,
            ok: false,
            note_id: id,
            modified_ms: 0,
            error: format!("save task panicked: {err}"),
            sync: current_notes_sync_snapshot(),
        },
    }
}
