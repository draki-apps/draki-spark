use crate::{
    ActiveContext, BrowserTab, ExecRequest, ExecResponse, FsDirEntry, FsStat, HttpRequest,
    HttpResponse, PreviewDocument, WindowInfo,
};

const UNAVAILABLE: &str = "host capability is not available";

pub trait HostApi {
    fn is_canceled(&self) -> bool {
        false
    }

    fn now_unix_ms(&self) -> u64 {
        0
    }

    fn kv_get(&self, _key: &str) -> Option<String> {
        None
    }

    fn kv_set(&self, _key: &str, _value: &str) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn log(&self, _level: &str, _message: &str) {}

    fn http_fetch(&self, _req: &HttpRequest) -> Result<HttpResponse, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_stat(&self, _path: &str) -> Result<FsStat, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_list_dir(&self, _path: &str) -> Result<Vec<FsDirEntry>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_read_bytes(&self, _path: &str) -> Result<Vec<u8>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_read_chunk(&self, _path: &str, _offset: u64, _len: u32) -> Result<Vec<u8>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_sqlite_query(
        &self,
        _db_path: &str,
        _sql: &str,
        _params_json: &str,
    ) -> Result<String, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn fs_write_bytes(&self, _path: &str, _data: &[u8], _owner_only: bool) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn exec_command(&self, _req: &ExecRequest) -> Result<ExecResponse, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn spawn_detached(&self, _req: &ExecRequest) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn render_preview(&self, _path: &str, _page: u32) -> Result<PreviewDocument, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn browser_list_tabs(&self) -> Result<Vec<BrowserTab>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn browser_active_page_html(&self) -> Result<Option<String>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn browser_enabled_sources_json(&self) -> Result<String, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn browser_focus_tab(
        &self,
        _browser: &str,
        _window_index: u32,
        _tab_index: u32,
    ) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ocr_recognize(&self, _image_path: &str) -> Result<String, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn capture_screen_region(&self) -> Result<Option<String>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn pick_screen_color(&self) -> Result<Option<String>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn pdf_op(&self, _op: &str, _args_json: &str) -> Result<String, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ax_list_windows(&self) -> Result<Vec<WindowInfo>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ax_focus_window(&self, _pid: u32, _title: &str, _window_id: u32) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ax_apply_preset(&self, _pid: u32, _preset: &str) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ax_collect_menu_json(&self, _pid: u32) -> Result<String, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn ax_invoke_menu_json(&self, _pid: u32, _path_json: &str) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn secret_get(&self, _account: &str) -> Result<Option<String>, String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn secret_set(&self, _account: &str, _value: &str, _biometric: bool) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }

    fn secret_delete(&self, _account: &str) -> Result<(), String> {
        Err(UNAVAILABLE.to_owned())
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct WasmHost;

#[cfg(target_arch = "wasm32")]
impl HostApi for WasmHost {
    fn is_canceled(&self) -> bool {
        crate::bindings::draki::spark_plugin::host::is_canceled()
    }

    fn now_unix_ms(&self) -> u64 {
        crate::bindings::draki::spark_plugin::host::now_unix_ms()
    }

    fn kv_get(&self, key: &str) -> Option<String> {
        crate::bindings::draki::spark_plugin::host::kv_get(key)
    }

    fn kv_set(&self, key: &str, value: &str) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::kv_set(key, value)
    }

    fn log(&self, level: &str, message: &str) {
        crate::bindings::draki::spark_plugin::host::log(level, message);
    }

    fn http_fetch(&self, req: &HttpRequest) -> Result<HttpResponse, String> {
        crate::bindings::draki::spark_plugin::host::http_fetch(req)
    }

    fn get_context(&self) -> Result<ActiveContext, String> {
        crate::bindings::draki::spark_plugin::host::get_context()
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        crate::bindings::draki::spark_plugin::host::fs_stat(path)
    }

    fn fs_list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
        crate::bindings::draki::spark_plugin::host::fs_list_dir(path)
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        crate::bindings::draki::spark_plugin::host::fs_read_bytes(path)
    }

    fn fs_read_chunk(&self, path: &str, offset: u64, len: u32) -> Result<Vec<u8>, String> {
        crate::bindings::draki::spark_plugin::host::fs_read_chunk(path, offset, len)
    }

    fn fs_sqlite_query(
        &self,
        db_path: &str,
        sql: &str,
        params_json: &str,
    ) -> Result<String, String> {
        crate::bindings::draki::spark_plugin::host::fs_sqlite_query(db_path, sql, params_json)
    }

    fn fs_write_bytes(&self, path: &str, data: &[u8], owner_only: bool) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::fs_write_bytes(path, data, owner_only)
    }

    fn exec_command(&self, req: &ExecRequest) -> Result<ExecResponse, String> {
        crate::bindings::draki::spark_plugin::host::exec_command(req)
    }

    fn spawn_detached(&self, req: &ExecRequest) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::spawn_detached(req)
    }

    fn render_preview(&self, path: &str, page: u32) -> Result<PreviewDocument, String> {
        crate::bindings::draki::spark_plugin::host::render_preview(path, page)
    }

    fn browser_list_tabs(&self) -> Result<Vec<BrowserTab>, String> {
        crate::bindings::draki::spark_plugin::host::browser_list_tabs()
    }

    fn browser_active_page_html(&self) -> Result<Option<String>, String> {
        crate::bindings::draki::spark_plugin::host::browser_active_page_html()
    }

    fn browser_enabled_sources_json(&self) -> Result<String, String> {
        crate::bindings::draki::spark_plugin::host::browser_enabled_sources_json()
    }

    fn browser_focus_tab(
        &self,
        browser: &str,
        window_index: u32,
        tab_index: u32,
    ) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::browser_focus_tab(
            browser,
            window_index,
            tab_index,
        )
    }

    fn ocr_recognize(&self, image_path: &str) -> Result<String, String> {
        crate::bindings::draki::spark_plugin::host::ocr_recognize(image_path)
    }

    fn capture_screen_region(&self) -> Result<Option<String>, String> {
        crate::bindings::draki::spark_plugin::host::capture_screen_region()
    }

    fn pick_screen_color(&self) -> Result<Option<String>, String> {
        crate::bindings::draki::spark_plugin::host::pick_screen_color()
    }

    fn pdf_op(&self, op: &str, args_json: &str) -> Result<String, String> {
        crate::bindings::draki::spark_plugin::host::pdf_op(op, args_json)
    }

    fn ax_list_windows(&self) -> Result<Vec<WindowInfo>, String> {
        crate::bindings::draki::spark_plugin::host::ax_list_windows()
    }

    fn ax_focus_window(&self, pid: u32, title: &str, window_id: u32) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::ax_focus_window(pid, title, window_id)
    }

    fn ax_apply_preset(&self, pid: u32, preset: &str) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::ax_apply_preset(pid, preset)
    }

    fn ax_collect_menu_json(&self, pid: u32) -> Result<String, String> {
        crate::bindings::draki::spark_plugin::host::ax_collect_menu_json(pid)
    }

    fn ax_invoke_menu_json(&self, pid: u32, path_json: &str) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::ax_invoke_menu_json(pid, path_json)
    }

    fn secret_get(&self, account: &str) -> Result<Option<String>, String> {
        crate::bindings::draki::spark_plugin::host::secret_get(account)
    }

    fn secret_set(&self, account: &str, value: &str, biometric: bool) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::secret_set(account, value, biometric)
    }

    fn secret_delete(&self, account: &str) -> Result<(), String> {
        crate::bindings::draki::spark_plugin::host::secret_delete(account)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl HostApi for WasmHost {}

#[cfg(test)]
mod tests {
    use super::*;

    struct KvHost {
        value: Option<String>,
    }

    impl HostApi for KvHost {
        fn kv_get(&self, key: &str) -> Option<String> {
            (key == "token").then(|| self.value.clone()).flatten()
        }

        fn is_canceled(&self) -> bool {
            false
        }
    }

    #[test]
    fn mocks_override_only_the_methods_they_need() {
        let host = KvHost {
            value: Some("abc".to_owned()),
        };
        assert_eq!(host.kv_get("token").as_deref(), Some("abc"));
        assert!(host.kv_get("other").is_none());
        assert!(!host.is_canceled());
        assert!(
            host.http_fetch(&HttpRequest {
                method: "GET".to_owned(),
                url: "https://example.com".to_owned(),
                headers: Vec::new(),
                body: None,
                timeout_ms: None,
            })
            .is_err()
        );
        assert_eq!(WasmHost.now_unix_ms(), 0);
    }
}
