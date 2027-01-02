use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use super::setup::truncate_chars;
use super::{StoreState, draki};

impl draki::spark_plugin::types::Host for StoreState {}

impl draki::spark_plugin::host::Host for StoreState {
    async fn is_canceled(&mut self) -> wasmtime::Result<bool> {
        Ok(self.cancel.is_cancelled() || self.scope_cancel.is_cancelled())
    }

    async fn now_unix_ms(&mut self) -> wasmtime::Result<u64> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        Ok(u64::try_from(millis).unwrap_or(u64::MAX))
    }

    async fn kv_get(&mut self, key: String) -> wasmtime::Result<Option<String>> {
        if let Some(hit) = self.host.kv_try_get_cached(&self.plugin_id, &key) {
            return Ok(hit);
        }
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let loaded = tokio::task::spawn_blocking(move || host.kv_get(&plugin_id, &key))
            .await
            .unwrap_or(None);
        Ok(loaded)
    }

    async fn kv_set(&mut self, key: String, value: String) -> wasmtime::Result<Result<(), String>> {
        let host = Arc::clone(&self.host);
        let plugin_id = self.plugin_id.clone();
        let result = tokio::task::spawn_blocking(move || host.kv_set(&plugin_id, &key, &value))
            .await
            .map_err(|err| format!("kv blocking task failed: {err}"))
            .and_then(|res| res);
        Ok(result)
    }

    async fn log(&mut self, level: String, message: String) -> wasmtime::Result<()> {
        let message = truncate_chars(&message, 2_000);
        eprintln!("spark-plugin[{}] {level}: {message}", self.plugin_id);
        Ok(())
    }

    async fn http_fetch(
        &mut self,
        req: draki::spark_plugin::types::HttpRequest,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::HttpResponse, String>> {
        Ok(self.perform_http(req).await)
    }

    async fn get_context(
        &mut self,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::ActiveContext, String>> {
        Ok(self.read_context())
    }

    async fn fs_stat(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::FsStat, String>> {
        Ok(self.stat_path(&path))
    }

    async fn fs_list_dir(
        &mut self,
        path: String,
    ) -> wasmtime::Result<Result<Vec<draki::spark_plugin::types::FsDirEntry>, String>> {
        Ok(self.list_dir(&path))
    }

    async fn fs_read_bytes(&mut self, path: String) -> wasmtime::Result<Result<Vec<u8>, String>> {
        Ok(self.read_bytes(&path))
    }

    async fn fs_read_chunk(
        &mut self,
        path: String,
        offset: u64,
        len: u32,
    ) -> wasmtime::Result<Result<Vec<u8>, String>> {
        Ok(self.read_chunk(&path, offset, len))
    }

    async fn fs_sqlite_query(
        &mut self,
        db_path: String,
        sql: String,
        params_json: String,
    ) -> wasmtime::Result<Result<String, String>> {
        Ok(self.sqlite_query(&db_path, &sql, &params_json))
    }

    async fn fs_write_bytes(
        &mut self,
        path: String,
        data: Vec<u8>,
        owner_only: bool,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.write_bytes(&path, &data, owner_only))
    }

    async fn exec_command(
        &mut self,
        req: draki::spark_plugin::types::ExecRequest,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::ExecResponse, String>> {
        Ok(self.run_command(req).await)
    }

    async fn spawn_detached(
        &mut self,
        req: draki::spark_plugin::types::ExecRequest,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.spawn_command(req).await)
    }

    async fn render_preview(
        &mut self,
        path: String,
        page: u32,
    ) -> wasmtime::Result<Result<draki::spark_plugin::types::PreviewDocument, String>> {
        Ok(self.preview_path(&path, page).await)
    }

    async fn browser_list_tabs(
        &mut self,
    ) -> wasmtime::Result<Result<Vec<draki::spark_plugin::types::BrowserTab>, String>> {
        Ok(self.list_browser_tabs())
    }

    async fn browser_active_page_html(
        &mut self,
    ) -> wasmtime::Result<Result<Option<String>, String>> {
        Ok(self.active_page_html())
    }

    async fn browser_enabled_sources_json(&mut self) -> wasmtime::Result<Result<String, String>> {
        Ok(self.enabled_browser_sources())
    }

    async fn browser_focus_tab(
        &mut self,
        browser: String,
        window_index: u32,
        tab_index: u32,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.focus_browser_tab(&browser, window_index, tab_index))
    }

    async fn ocr_recognize(
        &mut self,
        image_path: String,
    ) -> wasmtime::Result<Result<String, String>> {
        Ok(self.recognize_image(&image_path).await)
    }

    async fn capture_screen_region(&mut self) -> wasmtime::Result<Result<Option<String>, String>> {
        Ok(self.capture_region().await)
    }

    async fn pick_screen_color(&mut self) -> wasmtime::Result<Result<Option<String>, String>> {
        Ok(self.pick_color().await)
    }

    async fn pdf_op(
        &mut self,
        op: String,
        args_json: String,
    ) -> wasmtime::Result<Result<String, String>> {
        Ok(self.pdf_operation(&op, &args_json).await)
    }

    async fn ax_list_windows(
        &mut self,
    ) -> wasmtime::Result<Result<Vec<draki::spark_plugin::types::WindowInfo>, String>> {
        Ok(self.list_windows().await)
    }

    async fn ax_focus_window(
        &mut self,
        pid: u32,
        title: String,
        window_id: u32,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.focus_window(pid, &title, window_id).await)
    }

    async fn ax_apply_preset(
        &mut self,
        pid: u32,
        preset: String,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.apply_preset(pid, &preset).await)
    }

    async fn ax_collect_menu_json(&mut self, pid: u32) -> wasmtime::Result<Result<String, String>> {
        Ok(self.collect_menu(pid).await)
    }

    async fn ax_invoke_menu_json(
        &mut self,
        pid: u32,
        path_json: String,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.invoke_menu(pid, &path_json).await)
    }

    async fn secret_get(
        &mut self,
        account: String,
    ) -> wasmtime::Result<Result<Option<String>, String>> {
        Ok(self.read_secret(&account))
    }

    async fn secret_set(
        &mut self,
        account: String,
        value: String,
        biometric: bool,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(self.write_secret(&account, &value, biometric))
    }

    async fn secret_delete(&mut self, account: String) -> wasmtime::Result<Result<(), String>> {
        Ok(self.delete_secret(&account))
    }
}
