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
fn writes_png_for_urls_and_primary_action_saves_cleanly() {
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
    assert_eq!(items[0].primary_action.id, "save-desktop");
    let path = items[0].path.clone().unwrap();
    assert!(path.starts_with("/cache/spark/qr/"));
    assert!(host.files.borrow()[&path].starts_with(PNG_SIG));

    let outcome = execute_with(
        &host,
        &items[0].primary_action.id,
        &items[0].primary_action.target,
    )
    .unwrap();
    assert!(outcome.close_launcher);
    assert_eq!(
        outcome.toast.as_deref(),
        Some("Saved Spark QR.png to Desktop")
    );
    assert!(host.files.borrow()["/desk/Spark QR.png"].starts_with(PNG_SIG));

    // Context action invoked directly with a URL encodes and saves without pre-cached PNG.
    let direct = execute_with(&host, "save-desktop", "https://example.com/next").unwrap();
    assert!(direct.close_launcher);
    assert_eq!(
        direct.toast.as_deref(),
        Some("Saved Spark QR (2).png to Desktop")
    );
    assert!(host.files.borrow()["/desk/Spark QR (2).png"].starts_with(PNG_SIG));
}

#[test]
fn chinese_command_ascii_copy_and_missing_desktop_fallback() {
    let host = Host {
        files: RefCell::new(HashMap::new()),
        browser_url: None,
        browser_title: None,
        desktop: None,
    };
    let items = query_with(&host, &input(None, "二维码 hello")).unwrap();
    assert_eq!(items[0].badge.as_deref(), Some("Text"));
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "copy-text" && action.target == "hello")
    );
    assert!(
        items[0]
            .secondary_actions
            .iter()
            .any(|action| action.id == "copy-qr" && !action.target.is_empty())
    );
    let path = items[0].path.clone().unwrap();
    let fallback = execute_with(&host, "save-desktop", &path).unwrap();
    assert!(fallback.close_launcher);
    assert_eq!(fallback.copy_text.as_deref(), Some(path.as_str()));

    let preview_url = execute_with(&host, "preview", "https://example.com").unwrap();
    assert_eq!(
        preview_url.replace_query.as_deref(),
        Some("qr https://example.com")
    );
}
