use std::cell::RefCell;
use std::collections::HashMap;

use spark_plugin_guest::{ActionKind, ActiveContext, FsStat, HostApi, QueryInput};

use super::items::{execute_with, looks_like_url, query_with};
use super::png::PNG_SIG;

struct Host {
    files: RefCell<HashMap<String, Vec<u8>>>,
    browser_url: Option<String>,
    browser_title: Option<String>,
    desktop: Option<String>,
}

impl HostApi for Host {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "test".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: Some("Safari".into()),
            browser_url: self.browser_url.clone(),
            browser_title: self.browser_title.clone(),
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: None,
            desktop_dir: self.desktop.clone(),
        })
    }

    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        let exists = self.files.borrow().contains_key(path);
        Ok(FsStat {
            exists,
            is_dir: false,
            is_file: exists,
            size: self
                .files
                .borrow()
                .get(path)
                .map(|b| b.len() as u64)
                .unwrap_or(0),
            modified_ms: 1,
        })
    }

    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .borrow()
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".into())
    }

    fn fs_write_bytes(&self, path: &str, data: &[u8], _owner_only: bool) -> Result<(), String> {
        self.files
            .borrow_mut()
            .insert(path.to_owned(), data.to_vec());
        Ok(())
    }
}

fn input(trigger: Option<&str>, terms: &str) -> QueryInput {
    QueryInput {
        raw_query: terms.into(),
        trigger: trigger.map(str::to_owned),
        terms: terms.into(),
        limit: 5,
    }
}

#[test]
fn writes_png_for_urls_and_keeps_preview_inline() {
    assert_eq!(
        looks_like_url("www.example.com/a").as_deref(),
        Some("https://www.example.com/a")
    );
    let host = Host {
        files: RefCell::new(HashMap::new()),
        browser_url: Some("https://example.com/docs".into()),
        browser_title: Some("Docs".into()),
        desktop: Some("/desk".into()),
    };
    let items = query_with(&host, &input(Some("qr"), "")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Active Tab"));
    assert_eq!(items[0].primary_action.kind, ActionKind::PluginExecute);
    assert_eq!(items[0].primary_action.id, "preview");
    let path = items[0].path.clone().unwrap();
    assert!(path.starts_with("/cache/spark/qr/"));
    assert!(host.files.borrow()[&path].starts_with(PNG_SIG));
    let outcome = execute_with(&host, "preview", &path).unwrap();
    assert!(!outcome.close_launcher);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Scan QR code in preview pane")
    );
}

#[test]
fn chinese_command_and_desktop_save() {
    let host = Host {
        files: RefCell::new(HashMap::new()),
        browser_url: None,
        browser_title: None,
        desktop: Some("/desk".into()),
    };
    let items = query_with(&host, &input(None, "二维码 hello")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Text"));
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "copy-text")
    );
    let path = items[0].path.clone().unwrap();
    let saved = execute_with(&host, "save-desktop", &path).unwrap();
    assert!(saved.close_launcher);
    assert!(host.files.borrow().contains_key("/desk/Spark QR.png"));
}
