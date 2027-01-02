use std::collections::HashMap;
use std::path::PathBuf;

use spark_plugin_guest::{ActiveContext, FsDirEntry, FsStat, HostApi, QueryInput};

use super::parse::{
    EditorKind, collect_storage_paths, parse_jetbrains, parse_zed_cell, projects_from_raw,
};

pub(super) struct EditorHost {
    pub files: HashMap<String, Vec<u8>>,
    pub dirs: Vec<String>,
    pub mtimes: HashMap<String, u64>,
    pub sql: String,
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
            home_dir: Some("/acct/ada".into()),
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
        let modified_ms = self.mtimes.get(path).copied().unwrap_or(0);
        Ok(FsStat {
            exists,
            is_dir: exists,
            is_file: false,
            size: 0,
            modified_ms,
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
            (
                "/acct/ada/Library/Application Support/Code/User/globalStorage/storage.json".into(),
                storage.into_bytes(),
            ),
            (
                "/acct/ada/Library/Application Support/JetBrains/Idea/options/recentProjects.xml.json".into(),
                idea.into(),
            ),
        ]),
        dirs: vec![alpha.into(), "/work/idea".into(), "/work/zed".into()],
        mtimes: HashMap::new(),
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

#[test]
fn discovers_windows_and_linux_editor_workspaces_and_jetbrains_xml() {
    use super::guest::{HostOs, detect_os, jetbrains_base_dir, vscode_family_roots, zed_db_paths};
    use super::parse::{parse_jetbrains_with_home, resolve};

    assert_eq!(detect_os("windows"), HostOs::Windows);
    assert_eq!(detect_os("linux"), HostOs::Linux);
    assert_eq!(detect_os("macos"), HostOs::Macos);

    let win_roots = vscode_family_roots(HostOs::Windows, r"C:\Accounts\ada");
    assert_eq!(win_roots[0].0, r"C:\Accounts\ada\AppData\Roaming\Code");
    assert_eq!(win_roots[1].0, r"C:\Accounts\ada\AppData\Roaming\Cursor");
    assert_eq!(win_roots[2].0, r"C:\Accounts\ada\AppData\Roaming\Windsurf");
    assert_eq!(
        zed_db_paths(HostOs::Windows, r"C:\Accounts\ada"),
        vec![r"C:\Accounts\ada\AppData\Local\Zed\db\0-stable\db.sqlite".to_owned()]
    );
    assert_eq!(
        jetbrains_base_dir(HostOs::Windows, r"C:\Accounts\ada"),
        r"C:\Accounts\ada\AppData\Roaming\JetBrains"
    );

    let linux_roots = vscode_family_roots(HostOs::Linux, "/srv/acct/ada");
    assert_eq!(linux_roots[0].0, "/srv/acct/ada/.config/Code");
    assert_eq!(linux_roots[1].0, "/srv/acct/ada/.config/Cursor");
    assert_eq!(linux_roots[2].0, "/srv/acct/ada/.config/Windsurf");
    assert_eq!(
        zed_db_paths(HostOs::Linux, "/srv/acct/ada"),
        vec!["/srv/acct/ada/.local/share/zed/db/0-stable/db.sqlite".to_owned()]
    );
    assert_eq!(
        jetbrains_base_dir(HostOs::Linux, "/srv/acct/ada"),
        "/srv/acct/ada/.config/JetBrains"
    );

    assert_eq!(
        resolve("file:///C%3A/work/spark-win"),
        Some(PathBuf::from("C:/work/spark-win"))
    );

    let jb_xml = r#"
<application>
  <component name="RecentProjectsManager">
    <option name="additionalInfo">
      <map>
        <entry key="$USER_HOME$/repos/rustrover-app">
          <value><RecentProjectMetaInfo /></value>
        </entry>
      </map>
    </option>
  </component>
</application>
"#;
    assert_eq!(
        parse_jetbrains_with_home(jb_xml, Some("/srv/acct/ada")),
        vec!["/srv/acct/ada/repos/rustrover-app".to_owned()]
    );

    struct CrossHost {
        os: String,
        home: String,
        dir_entries: HashMap<String, Vec<FsDirEntry>>,
        files: HashMap<String, Vec<u8>>,
        existing_dirs: Vec<String>,
        zed_dbs: HashMap<String, String>,
    }
    impl HostApi for CrossHost {
        fn get_context(&self) -> Result<ActiveContext, String> {
            Ok(ActiveContext {
                os: self.os.clone(),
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
                home_dir: Some(self.home.clone()),
                desktop_dir: None,
            })
        }
        fn fs_list_dir(&self, path: &str) -> Result<Vec<FsDirEntry>, String> {
            self.dir_entries
                .get(path)
                .cloned()
                .ok_or_else(|| "no dir".into())
        }
        fn fs_read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
            self.files
                .get(path)
                .cloned()
                .ok_or_else(|| "no file".into())
        }
        fn fs_stat(&self, path: &str) -> Result<FsStat, String> {
            let exists = self.existing_dirs.iter().any(|d| d == path);
            Ok(FsStat {
                exists,
                is_dir: exists,
                is_file: false,
                size: 0,
                modified_ms: 0,
            })
        }
        fn fs_sqlite_query(&self, db: &str, _sql: &str, _params: &str) -> Result<String, String> {
            self.zed_dbs.get(db).cloned().ok_or_else(|| "no db".into())
        }
    }

    let jb_dir = r"C:\Accounts\ada\AppData\Roaming\JetBrains";
    let rr_dir = r"C:\Accounts\ada\AppData\Roaming\JetBrains\RustRover2024.3";
    let win_host = CrossHost {
        os: "windows".into(),
        home: r"C:\Accounts\ada".into(),
        dir_entries: HashMap::from([(
            jb_dir.into(),
            vec![FsDirEntry {
                name: "RustRover2024.3".into(),
                path: rr_dir.into(),
                is_dir: true,
                size: 0,
            }],
        )]),
        files: HashMap::from([
            (
                r"C:\Accounts\ada\AppData\Roaming\Cursor\User\globalStorage\storage.json".into(),
                br#"{"folders":[{"folderUri":"file:///C%3A/work/cursor-win"}]}"#.to_vec(),
            ),
            (
                format!(r"{rr_dir}\options\recentProjects.xml"),
                jb_xml.as_bytes().to_vec(),
            ),
        ]),
        existing_dirs: vec![
            "C:/work/cursor-win".into(),
            r"C:\work\zed-win".into(),
            r"C:\Accounts\ada\repos\rustrover-app".into(),
        ],
        zed_dbs: HashMap::from([(
            r"C:\Accounts\ada\AppData\Local\Zed\db\0-stable\db.sqlite".into(),
            r#"[[ "[\"C:\\\\work\\\\zed-win\"]" ]]"#.into(),
        )]),
    };
    let items = super::guest::query_with(
        &win_host,
        &QueryInput {
            raw_query: "proj".into(),
            trigger: Some("proj".into()),
            terms: String::new(),
            limit: 10,
        },
    )
    .unwrap();
    assert!(
        items
            .iter()
            .any(|i| i.title == "cursor-win" && i.badge.as_deref() == Some("Cursor"))
    );
    assert!(
        items
            .iter()
            .any(|i| i.title == "zed-win" && i.badge.as_deref() == Some("Zed"))
    );
    assert!(
        items
            .iter()
            .any(|i| i.title == "rustrover-app" && i.badge.as_deref() == Some("JetBrains"))
    );
}

#[test]
fn preserves_out_of_scope_user_workspaces_while_filtering_in_scope_missing_dirs() {
    struct ScopedHost {
        home: String,
        allowed_roots: Vec<String>,
        files: HashMap<String, Vec<u8>>,
        in_scope_dirs: Vec<String>,
        in_scope_files: Vec<String>,
        zed_sql: String,
    }
    impl HostApi for ScopedHost {
        fn get_context(&self) -> Result<ActiveContext, String> {
            Ok(ActiveContext {
                os: "linux".into(),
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
                home_dir: Some(self.home.clone()),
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
            if path.starts_with("/io-broken/") {
                return Err("input/output error".into());
            }
            let in_allowed = self
                .allowed_roots
                .iter()
                .any(|r| path == r || path.starts_with(&format!("{r}/")));
            if !in_allowed {
                return Err("outside the allowed scope".into());
            }
            let is_dir = self.in_scope_dirs.iter().any(|d| d == path);
            let is_file = self.in_scope_files.iter().any(|f| f == path);
            Ok(FsStat {
                exists: is_dir || is_file,
                is_dir,
                is_file,
                size: 0,
                modified_ms: 0,
            })
        }
        fn fs_sqlite_query(&self, _db: &str, _sql: &str, _params: &str) -> Result<String, String> {
            Ok(self.zed_sql.clone())
        }
    }

    let home = "/srv/acct/ada";
    let storage = r#"{"folders":[
        {"folderUri":"file:///srv/acct/ada/repos/live-workspace"},
        {"folderUri":"file:///srv/acct/ada/.config/Code/Workspaces/deleted-stale"},
        {"folderUri":"file:///srv/acct/ada/.config/Code/User/settings.json"},
        {"folderUri":"file:///srv/acct/ada/.config/Code/Workspaces/kept-in-scope"},
        {"folderUri":"file:///io-broken/unreadable"}
    ]}"#;
    let host = ScopedHost {
        home: home.into(),
        allowed_roots: vec![format!("{home}/.config"), format!("{home}/.local/share")],
        files: HashMap::from([(
            format!("{home}/.config/Code/User/globalStorage/storage.json"),
            storage.as_bytes().to_vec(),
        )]),
        in_scope_dirs: vec![format!("{home}/.config/Code/Workspaces/kept-in-scope")],
        in_scope_files: vec![format!("{home}/.config/Code/User/settings.json")],
        zed_sql: r#"[["/srv/acct/ada/repos/zed-outside","/srv/acct/ada/.local/share/zed/gone"]]"#
            .into(),
    };
    let items = super::guest::query_with(
        &host,
        &QueryInput {
            raw_query: "proj".into(),
            trigger: Some("proj".into()),
            terms: String::new(),
            limit: 20,
        },
    )
    .unwrap();
    let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
    for expected in ["live-workspace", "zed-outside", "kept-in-scope"] {
        assert!(
            titles.contains(&expected),
            "missing {expected} in {titles:?}"
        );
    }
    for dropped in ["deleted-stale", "gone", "settings.json", "unreadable"] {
        assert!(
            !titles.contains(&dropped),
            "unexpected {dropped} in {titles:?}"
        );
    }
}
