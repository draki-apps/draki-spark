use super::super::*;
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
        self.webdav_remote_path = value;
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
        let view =
            crate::runtime_bridge::save_webdav_config(&crate::runtime_bridge::WebDavDraft {
                server_url: self.webdav_server_url.clone(),
                username: self.webdav_username.clone(),
                password: self.webdav_password.clone(),
                remote_path: self.webdav_remote_path.clone(),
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
