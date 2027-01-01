use std::collections::HashMap;
use std::path::PathBuf;

use spark_plugin_guest::{ActiveContext, FsStat, HostApi, QueryInput};

use super::parse::{
    EditorKind, collect_storage_paths, parse_jetbrains, parse_zed_cell, projects_from_raw,
};

struct EditorHost {
    files: HashMap<String, Vec<u8>>,
    dirs: Vec<String>,
    sql: String,
}

impl HostApi for EditorHost {
    fn get_context(&self) -> Result<ActiveContext, String> {
        Ok(ActiveContext {
            os: "macos".into(),
            active_dir: None,
            selected_files: Vec::new(),
            frontmost_app: None,
            frontmost_bundle_id: None,
            frontmost_pid: None,
            browser_app: None,
            browser_url: None,
            browser_title: None,
            config_dir: "/cfg".into(),
            cache_dir: "/cache".into(),
            home_dir: Some("/Users/ada".into()),
            desktop_dir: None,
        })
    }
    fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| "missing".into())
    }
    fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
        let exists = self.dirs.iter().any(|dir| dir == path);
        Ok(FsStat {
            exists,
            is_dir: exists,
            is_file: false,
            size: 0,
            modified_ms: 0,
        })
    }
    fn fs_sqlite_query(&self, _db: &str, _sql: &str, _params: &str) -> Result<String, String> {
        Ok(self.sql.clone())
    }
}

#[test]
fn storage_json_and_jetbrains_and_zed_become_open_actions() {
    let alpha = "/work/alpha";
    let storage = format!(r#"{{"folders":[{{"folderUri":"file://{alpha}"}}]}}"#);
    let idea = r#"{"recentPaths":[{"path":"/work/idea"}]}"#;
    let host = EditorHost {
        files: HashMap::from([
            ("/Users/ada/Library/Application Support/Code/User/globalStorage/storage.json".into(), storage.into_bytes()),
            ("/Users/ada/Library/Application Support/JetBrains/Idea/options/recentProjects.xml.json".into(), idea.into()),
        ]),
        dirs: vec![alpha.into(), "/work/idea".into(), "/work/zed".into()],
        sql: r#"[["/work/zed"]]"#.into(),
    };
    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj".into(),
            trigger: Some("proj".into()),
            terms: "".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(
        items
            .iter()
            .any(|item| item.badge.as_deref() == Some("VS Code")
                && item.primary_action.app_name.as_deref() == Some("Visual Studio Code"))
    );
    assert!(
        items
            .iter()
            .any(|item| item.badge.as_deref() == Some("JetBrains"))
    );
    assert!(
        items
            .iter()
            .any(|item| item.badge.as_deref() == Some("Zed"))
    );
    assert!(items.iter().all(|item| {
        item.secondary_actions
            .iter()
            .any(|action| action.id == "reveal")
    }));
    assert_eq!(
        parse_zed_cell("[\"/a\",\"/b\"]"),
        vec!["/a".to_owned(), "/b".to_owned()]
    );
    assert_eq!(
        collect_storage_paths(r#"{"folders":[{"folderUri":"file:///work/alpha"}]}"#).len(),
        1
    );
    assert_eq!(parse_jetbrains(idea), vec!["/work/idea".to_owned()]);
    let projects = projects_from_raw(EditorKind::Cursor, &["/missing".into()], |_| false);
    assert!(projects.is_empty());
    let _ = PathBuf::from(alpha);
}
