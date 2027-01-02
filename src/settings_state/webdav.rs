use super::super::*;

const TOGGLE_SYNC_NOTES_ACTION: &str = "__spark_toggle_sync_notes__";
const SYNC_NOTES_PAUSED_TAG: &str = "Quick Notes: paused";
const SYNC_NOTES_PAUSED_SUFFIX: &str = " · Quick Notes: paused";
const SYNC_NOTES_ON_PREFIX: &str = "__sync_notes_on__:";
const SYNC_NOTES_OFF_PREFIX: &str = "__sync_notes_off__:";

impl State {
    pub(crate) fn do_set_webdav_server_url(&mut self, value: String) {
        self.webdav_server_url = value;
    }
    pub(crate) fn do_set_webdav_username(&mut self, value: String) {
        self.webdav_username = value;
    }
    pub(crate) fn do_set_webdav_password(&mut self, value: String) {
        self.webdav_password = value;
    }
    pub(crate) fn do_set_webdav_remote_path(&mut self, value: String) {
        if value == TOGGLE_SYNC_NOTES_ACTION {
            self.do_toggle_webdav_sync_notes();
            return;
        }
        self.webdav_remote_path = value;
    }
    pub(crate) fn do_toggle_webdav_sync_notes(&mut self) {
        let next = !self.webdav_sync_notes_enabled();
        self.set_webdav_sync_notes_enabled(next);
    }
    pub(crate) fn webdav_sync_notes_enabled(&self) -> bool {
        !self.webdav_last_status.contains(SYNC_NOTES_PAUSED_TAG)
    }
    fn set_webdav_sync_notes_enabled(&mut self, enabled: bool) {
        let base = self
            .webdav_last_status
            .replace(SYNC_NOTES_PAUSED_SUFFIX, "")
            .replace(SYNC_NOTES_PAUSED_TAG, "");
        let trimmed = base.trim();
        self.webdav_last_status = match (enabled, trimmed.is_empty()) {
            (true, _) => trimmed.to_string(),
            (false, true) => SYNC_NOTES_PAUSED_TAG.to_string(),
            (false, false) => format!("{trimmed}{SYNC_NOTES_PAUSED_SUFFIX}"),
        };
    }
    pub(crate) fn do_toggle_webdav_auto_sync(&mut self) {
        self.webdav_auto_sync = !self.webdav_auto_sync;
    }
    pub(crate) fn do_toggle_webdav_allow_insecure_http(&mut self) {
        self.webdav_allow_insecure_http = !self.webdav_allow_insecure_http;
    }
    pub(crate) fn do_save_webdav(&mut self) {
        match self.persist_webdav() {
            Ok(()) => self.status_toast = "WebDAV settings saved".to_string(),
            Err(err) => self.status_toast = format!("Could not save WebDAV settings: {err}"),
        }
    }
    pub(crate) fn do_clear_webdav(&mut self) {
        match crate::runtime_bridge::clear_webdav_config() {
            Ok(view) => {
                self.apply_webdav_view(view);
                self.status_toast = "WebDAV credentials cleared".to_string();
            }
            Err(err) => self.status_toast = format!("Could not clear WebDAV settings: {err}"),
        }
    }
    pub(crate) fn do_test_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Testing connection…",
            crate::runtime_bridge::webdav_test_async,
        )
    }
    pub(crate) fn do_push_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Pushing configuration…",
            crate::runtime_bridge::webdav_push_async,
        )
    }
    pub(crate) fn do_pull_webdav(&mut self) -> crate::runtime_bridge::WebDavFuture {
        self.webdav_future(
            "Pulling configuration…",
            crate::runtime_bridge::webdav_pull_async,
        )
    }
    pub(crate) fn do_apply_webdav(&mut self, feedback: crate::runtime_bridge::WebDavFeedback) {
        let message = feedback.message.clone();
        let ok = feedback.ok;
        self.apply_webdav_view(feedback.config);
        if !message.is_empty() {
            self.status_toast = message.clone();
        }
        if ok {
            self.reload_local();
            if !message.is_empty() {
                self.status_toast = message;
            }
        }
    }
    pub(crate) fn webdav_future(
        &mut self,
        pending: &str,
        run: fn() -> crate::runtime_bridge::WebDavFuture,
    ) -> crate::runtime_bridge::WebDavFuture {
        if let Err(err) = self.persist_webdav() {
            let message = format!("Could not save WebDAV settings: {err}");
            self.status_toast = message.clone();
            return Box::pin(async move {
                crate::runtime_bridge::WebDavFeedback {
                    ok: false,
                    message,
                    config: crate::runtime_bridge::load_webdav_config(),
                }
            });
        }
        self.status_toast = pending.to_string();
        run()
    }
    pub(crate) fn persist_webdav(&mut self) -> anyhow::Result<()> {
        let prefix = if self.webdav_sync_notes_enabled() {
            SYNC_NOTES_ON_PREFIX
        } else {
            SYNC_NOTES_OFF_PREFIX
        };
        let view =
            crate::runtime_bridge::save_webdav_config(&crate::runtime_bridge::WebDavDraft {
                server_url: self.webdav_server_url.clone(),
                username: self.webdav_username.clone(),
                password: self.webdav_password.clone(),
                remote_path: format!("{prefix}{}", self.webdav_remote_path),
                auto_sync: self.webdav_auto_sync,
                allow_insecure_http: self.webdav_allow_insecure_http,
            })?;
        self.apply_webdav_view(view);
        Ok(())
    }
    pub(crate) fn apply_webdav_view(&mut self, view: crate::runtime_bridge::WebDavView) {
        self.webdav_server_url = view.server_url;
        self.webdav_username = view.username;
        self.webdav_password = view.password;
        self.webdav_password_saved = view.password_saved;
        self.webdav_remote_path = view.remote_path;
        self.webdav_auto_sync = view.auto_sync;
        self.webdav_allow_insecure_http = view.allow_insecure_http;
        self.webdav_last_status = view.last_sync_status;
        self.webdav_last_sync = view.last_sync_label;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn active_test_config_dir() -> PathBuf {
        crate::runtime_bridge::plugin_directories()
            .into_iter()
            .find(|path| path.ends_with("config/plugins"))
            .and_then(|path| path.parent().map(std::path::Path::to_path_buf))
            .expect("isolated test config dir")
    }

    struct WebDavTestCleanup {
        config_dir: PathBuf,
    }

    impl WebDavTestCleanup {
        fn new() -> Self {
            let _ = crate::runtime_bridge::clear_webdav_config();
            let config_dir = active_test_config_dir();
            let _ = std::fs::remove_dir_all(config_dir.join(spark_core::notes::NOTES_DIR_NAME));
            Self { config_dir }
        }
    }

    impl Drop for WebDavTestCleanup {
        fn drop(&mut self) {
            let _ = crate::runtime_bridge::clear_webdav_config();
            let _ =
                std::fs::remove_dir_all(self.config_dir.join(spark_core::notes::NOTES_DIR_NAME));
        }
    }

    #[test]
    fn webdav_state_toggles_sync_notes_persists_without_prefix_and_surfaces_note_counts() {
        let _guard = crate::runtime_bridge::launcher_test_guard();
        let cleanup = WebDavTestCleanup::new();

        let notes = spark_core::notes::NotesStore::new(&cleanup.config_dir);
        notes.save_note("daily.md", "# Daily\n").unwrap();
        notes.save_note("ideas.md", "# Ideas\n").unwrap();
        notes
            .save_note("ideas.conflict-20270102-030000.md", "# Ideas (remote)\n")
            .unwrap();

        let mut state = State::default();
        state.load_settings();
        assert!(state.webdav_sync_notes_enabled());
        assert!(state.webdav_auto_sync);
        assert_eq!(state.webdav_last_sync, "Never · 3 notes · 1 conflict");
        assert_eq!(
            state.webdav_remote_path,
            spark_core::webdav_sync::DEFAULT_REMOTE_PATH
        );

        state.webdav_last_status = "Pushed 1 config file to WebDAV".to_string();
        state.set_webdav_remote_path("team/spark-bundle.json".to_string());
        state.set_webdav_remote_path(TOGGLE_SYNC_NOTES_ACTION.to_string());
        assert!(!state.webdav_sync_notes_enabled());
        assert_eq!(
            state.webdav_last_status,
            "Pushed 1 config file to WebDAV · Quick Notes: paused"
        );
        state.set_webdav_remote_path(TOGGLE_SYNC_NOTES_ACTION.to_string());
        assert!(state.webdav_sync_notes_enabled());
        assert_eq!(state.webdav_last_status, "Pushed 1 config file to WebDAV");

        state.set_webdav_server_url("https://dav.example.com/dav/".to_string());
        state.set_webdav_username("ada".to_string());
        state.set_webdav_password("secret-webdav-pw".to_string());
        state.set_webdav_remote_path(TOGGLE_SYNC_NOTES_ACTION.to_string());
        state.save_webdav();

        assert_eq!(state.status_toast, "WebDAV settings saved");
        assert_eq!(state.webdav_password, "");
        assert!(state.webdav_password_saved);
        assert_eq!(state.webdav_remote_path, "team/spark-bundle.json");
        assert!(!state.webdav_sync_notes_enabled());
        assert_eq!(state.webdav_last_sync, "Never · 3 notes · 1 conflict");

        let on_disk = spark_core::WebDavConfig::load_or_default(&cleanup.config_dir);
        assert_eq!(on_disk.remote_path, "team/spark-bundle.json");
        assert!(!on_disk.sync_notes);

        let mut reloaded = State::default();
        reloaded.load_settings();
        assert!(!reloaded.webdav_sync_notes_enabled());
        assert_eq!(reloaded.webdav_remote_path, "team/spark-bundle.json");
        assert_eq!(reloaded.webdav_last_sync, "Never · 3 notes · 1 conflict");

        reloaded.set_webdav_remote_path(TOGGLE_SYNC_NOTES_ACTION.to_string());
        assert!(reloaded.webdav_sync_notes_enabled());
        reloaded.save_webdav();
        assert!(spark_core::WebDavConfig::load_or_default(&cleanup.config_dir).sync_notes);

        let mut reenabled = State::default();
        reenabled.load_settings();
        assert!(reenabled.webdav_sync_notes_enabled());
    }
}
