use std::path::Path;
use std::sync::Arc;
#[cfg(not(test))]
use std::time::Duration;
use std::time::Instant;

use spark_core::clipboard::{ClipboardActionEffect, record_watched_image, record_watched_text};

use super::buffer::{clipboard_image_due, pasteboard_change_count};
use super::launcher::{hide_launcher, launcher_is_visible};
use super::pasteboard::{
    clipboard_poll_delay, pasteboard_is_concealed, pasteboard_text_due, write_clipboard_png_file,
};
use super::runtime::SparkRuntime;
use super::triggers::lock_mutex;
use super::types::ActionFeedback;

pub(in crate::runtime_bridge) struct ClipboardWatchCursor {
    last_text: String,
    quiet_polls: u32,
    last_image_change: Option<isize>,
    last_text_change: Option<isize>,
    last_image_at: Instant,
}

impl ClipboardWatchCursor {
    pub(in crate::runtime_bridge) fn new(
        initial_text: String,
        initial_change: Option<isize>,
        now: Instant,
    ) -> Self {
        Self {
            last_text: initial_text,
            quiet_polls: 0,
            last_image_change: initial_change,
            last_text_change: initial_change,
            last_image_at: now,
        }
    }

    pub(in crate::runtime_bridge) fn next_delay(&self, visible: bool) -> std::time::Duration {
        clipboard_poll_delay(self.quiet_polls, visible)
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::runtime_bridge) fn step<P, C, I, R, W>(
        &mut self,
        clipboard_enabled: bool,
        now: Instant,
        mut probe_change_count: P,
        mut is_concealed: C,
        mut poll_image: I,
        mut read_text: R,
        mut on_new_text: W,
    ) where
        P: FnMut() -> Option<isize>,
        C: FnMut() -> bool,
        I: FnMut(),
        R: FnMut() -> anyhow::Result<String>,
        W: FnMut(&str),
    {
        if !clipboard_enabled {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        }
        let current_change = probe_change_count();
        if let Some(seq) = current_change
            && self.last_image_change == Some(seq)
            && self.last_text_change == Some(seq)
        {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        }
        let elapsed = now.saturating_duration_since(self.last_image_at);
        let image_due = clipboard_image_due(self.last_image_change, current_change, elapsed);
        let text_due = pasteboard_text_due(self.last_text_change, current_change);
        if !image_due && !text_due {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        }
        if image_due {
            self.last_image_change = current_change;
            self.last_image_at = now;
        }
        if text_due {
            self.last_text_change = current_change;
        }
        if is_concealed() {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        }
        if image_due {
            poll_image();
        }
        let Some(text) = text_due.then(&mut read_text).and_then(Result::ok) else {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        };
        if text.is_empty() || text == self.last_text {
            self.quiet_polls = self.quiet_polls.saturating_add(1);
            return;
        }
        self.quiet_polls = 0;
        self.last_text = text.clone();
        on_new_text(&text);
    }
}

impl SparkRuntime {
    pub(in crate::runtime_bridge) fn spawn_clipboard_watcher(self: &Arc<Self>) {
        let runtime = Arc::clone(self);
        let shutdown = self.scope.token();
        let _guard = self.tokio.enter();
        self.scope.spawn(async move {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => {}
                _ = runtime.watch_clipboard() => {}
            }
        });
    }

    pub(in crate::runtime_bridge) async fn watch_clipboard(&self) {
        let initial_change = pasteboard_change_count();
        let initial_text = if pasteboard_is_concealed() {
            String::new()
        } else {
            self.read_os_clipboard().unwrap_or_default()
        };
        let mut cursor = ClipboardWatchCursor::new(initial_text, initial_change, Instant::now());
        loop {
            tokio::time::sleep(cursor.next_delay(launcher_is_visible())).await;
            cursor.step(
                self.hub.is_core_enabled("clipboard"),
                Instant::now(),
                pasteboard_change_count,
                pasteboard_is_concealed,
                || self.ingest_clipboard_image_unchecked(),
                || self.read_os_clipboard(),
                |text| {
                    let source = self.clipboard_source_name();
                    if let Err(err) =
                        record_watched_text(self.engine.clipboard(), text, source.as_deref(), false)
                    {
                        eprintln!("spark: clipboard history: {err}");
                    }
                },
            );
        }
    }

    fn ingest_clipboard_image_unchecked(&self) {
        let Some((bytes, width, height)) = spark_core::ocr::read_clipboard_png() else {
            return;
        };
        let source = self.clipboard_source_name();
        let store = Arc::clone(self.engine.clipboard());
        match record_watched_image(&store, &bytes, width, height, source.as_deref(), false) {
            Ok(Some((id, path))) => {
                let cancel = self.scope.token().child_token();
                let store = Arc::clone(&store);
                self.scope.spawn(async move {
                    match spark_core::ocr::recognize_text_async(path, cancel).await {
                        Ok(text) if !text.trim().is_empty() => {
                            if let Err(err) = store.update_ocr_text(id, &text) {
                                eprintln!("spark: clipboard ocr: {err}");
                            }
                        }
                        Ok(_) => {}
                        Err(err) => eprintln!("spark: clipboard ocr: {err}"),
                    }
                });
            }
            Ok(None) => {}
            Err(err) => eprintln!("spark: clipboard image: {err}"),
        }
    }

    pub(in crate::runtime_bridge) fn clipboard_source_name(&self) -> Option<String> {
        if let Some(app) = crate::window_focus::external_frontmost_app()
            && let Some(name) = app.name.filter(|name| !name.is_empty())
        {
            return Some(name);
        }
        lock_mutex(&self.clipboard_source_app).clone()
    }

    pub(in crate::runtime_bridge) async fn execute_clipboard_action(
        &self,
        query: &str,
        item_id: &str,
        action_id: &str,
        payload: &str,
    ) -> ActionFeedback {
        let effect = match self
            .engine
            .clipboard()
            .execute_action(item_id, action_id, payload)
        {
            Ok(effect) => effect,
            Err(err) => return ActionFeedback::toast(format!("Clipboard action failed: {err}")),
        };
        match effect {
            ClipboardActionEffect::Refreshed { toast } => {
                let generation = self.begin_search();
                let search = self.search_snapshot(generation, query).await;
                ActionFeedback::refreshed(toast, search)
            }
            ClipboardActionEffect::CopyImage { path } => match write_clipboard_png_file(&path) {
                Ok(()) => {
                    self.engine.record_activation(query, item_id);
                    ActionFeedback::toast("Copied image")
                }
                Err(err) => ActionFeedback::toast(format!("Copy image failed: {err}")),
            },
            ClipboardActionEffect::PasteImage { path } => {
                self.paste_clipboard_image(query, item_id, &path).await
            }
        }
    }

    async fn paste_clipboard_image(
        &self,
        query: &str,
        item_id: &str,
        path: &Path,
    ) -> ActionFeedback {
        if let Err(err) = write_clipboard_png_file(path) {
            return ActionFeedback::toast(format!("Paste image failed: {err}"));
        }
        self.engine.record_activation(query, item_id);
        hide_launcher();
        #[cfg(all(target_os = "macos", not(test)))]
        {
            tokio::time::sleep(Duration::from_millis(160)).await;
            let _ = std::process::Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg("tell application \"System Events\" to keystroke \"v\" using command down")
                .status();
            return ActionFeedback::toast("Pasted image");
        }
        #[cfg(all(any(target_os = "windows", target_os = "linux"), not(test)))]
        {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let _ = crate::window_focus::restore_previous_focus();
            tokio::time::sleep(Duration::from_millis(60)).await;
            let ok = tokio::task::spawn_blocking(crate::window_focus::synthesize_paste_keystroke)
                .await
                .unwrap_or(false);
            return ActionFeedback::toast(if ok {
                "Pasted image"
            } else {
                "Copied image to clipboard"
            });
        }
        #[allow(unreachable_code)]
        ActionFeedback::toast("Pasted image")
    }
}

#[cfg(test)]
mod clipboard_bridge_tests {
    use crate::runtime_bridge::browse::launcher_test_guard;
    use crate::runtime_bridge::launcher::install;
    use crate::runtime_bridge::pasteboard::{set_test_pasteboard_concealed, take_test_copied_png};
    use crate::runtime_bridge::{
        activate_secondary_async, reset_secondary_slot_guard, search_async,
    };

    const MINIMAL_1X1_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    #[test]
    fn activate_dispatches_clipboard_pin_delete_clear_unpinned_and_image_copy_paste() {
        let _guard = launcher_test_guard();
        set_test_pasteboard_concealed(false);
        let _ = take_test_copied_png();
        let runtime = install();
        let store = runtime.engine.clipboard();
        store.clear().expect("clear baseline");

        assert!(store.record("keep-me", Some("Notes")).unwrap());
        assert!(store.record("drop-me", Some("Notes")).unwrap());
        let (img_id, img_path) = store
            .record_new_image(MINIMAL_1X1_PNG, 1, 1, Some("Preview"))
            .unwrap()
            .expect("stored png");

        let snap = runtime.tokio.block_on(search_async("cb ".to_string()));
        assert_eq!(snap.items.len(), 3);
        let img_item_id = format!("clipboard:{img_id}");

        reset_secondary_slot_guard();
        let copied = runtime
            .tokio
            .block_on(activate_secondary_async(img_item_id.clone(), 1));
        assert_eq!(copied.toast, "Copied image");
        let (copied_path, copied_bytes) = take_test_copied_png().expect("copied png recorded");
        assert_eq!(copied_path, img_path);
        assert_eq!(copied_bytes, MINIMAL_1X1_PNG);

        reset_secondary_slot_guard();
        let pasted = runtime
            .tokio
            .block_on(activate_secondary_async(img_item_id, 0));
        assert_eq!(pasted.toast, "Pasted image");
        assert_eq!(take_test_copied_png().unwrap().1, MINIMAL_1X1_PNG);

        let keep_row = snap
            .items
            .iter()
            .find(|item| item.title == "keep-me")
            .expect("keep-me row");
        reset_secondary_slot_guard();
        let pinned = runtime
            .tokio
            .block_on(activate_secondary_async(keep_row.id.clone(), 1));
        assert_eq!(pinned.toast, "Pinned");
        assert!(pinned.refresh);
        assert_eq!(pinned.search.items[0].badge, "Pinned");

        let drop_row = pinned
            .search
            .items
            .iter()
            .find(|item| item.title == "drop-me")
            .expect("drop-me row");
        reset_secondary_slot_guard();
        let deleted = runtime
            .tokio
            .block_on(activate_secondary_async(drop_row.id.clone(), 2));
        assert_eq!(deleted.toast, "Deleted clipboard item");
        assert!(deleted.refresh);
        assert_eq!(deleted.search.items.len(), 2);

        reset_secondary_slot_guard();
        let cleared = runtime
            .tokio
            .block_on(activate_secondary_async(keep_row.id.clone(), 3));
        assert_eq!(cleared.toast, "Cleared 1 unpinned item");
        assert!(cleared.refresh);
        assert_eq!(cleared.search.items.len(), 1);
        assert_eq!(cleared.search.items[0].title, "keep-me");
    }
}
