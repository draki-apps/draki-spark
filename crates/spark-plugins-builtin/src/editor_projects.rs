//! Recent VS Code, Cursor, and Zed project folders.

use std::path::{Path, PathBuf};

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft, ShellCommand};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "editor-projects",
    name: "Editor Projects",
    description: "Open recent VS Code, Cursor, and Zed projects",
    trigger: "code",
    icon_key: "code",
    accent_hex: "#32D74B",
    category: "Development",
    placeholder: "Search projects",
    debounce_ms: 40,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorKind {
    VsCode,
    Cursor,
    Zed,
}

impl EditorKind {
    fn badge(self) -> &'static str {
        match self {
            Self::VsCode => "VS Code",
            Self::Cursor => "Cursor",
            Self::Zed => "Zed",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::VsCode => "code",
            Self::Cursor => "cursor",
            Self::Zed => "zed",
        }
    }

    fn app_name(self) -> &'static str {
        match self {
            Self::VsCode => "Visual Studio Code",
            Self::Cursor => "Cursor",
            Self::Zed => "Zed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Project {
    pub editor: EditorKind,
    pub path: PathBuf,
}

#[derive(Clone, Default)]
pub(crate) struct EditorProjectsPlugin;

impl EditorProjectsPlugin {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let token = cancel.clone();
        let projects = util::blocking(cancel, move || discover_default_projects(&token))
            .await
            .unwrap_or_default();
        if cancel.is_cancelled() {
            return Vec::new();
        }
        items_from_projects(&projects, util::search_text(ctx))
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        if action_id != "open" {
            anyhow::bail!("unsupported editor action `{action_id}`");
        }
        let value: serde_json::Value = serde_json::from_str(payload)?;
        let editor = value
            .get("editor")
            .and_then(|entry| entry.as_str())
            .unwrap_or("");
        let path = value
            .get("path")
            .and_then(|entry| entry.as_str())
            .unwrap_or("");
        let kind = match editor {
            "code" => EditorKind::VsCode,
            "cursor" => EditorKind::Cursor,
            "zed" => EditorKind::Zed,
            _ => anyhow::bail!("unknown editor `{editor}`"),
        };
        let project = PathBuf::from(path);
        if !project.is_dir() {
            anyhow::bail!("project directory does not exist");
        }
        open_in_editor(kind, &project, cancel).await
    }
}

impl BuiltinPlugin for EditorProjectsPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

pub(crate) struct EditorRoots {
    pub vscode: Vec<PathBuf>,
    pub cursor: Vec<PathBuf>,
    pub zed_dbs: Vec<PathBuf>,
}

pub(crate) fn discover_projects(roots: &EditorRoots, cancel: &CancellationToken) -> Vec<Project> {
    if cancel.is_cancelled() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for root in &roots.vscode {
        if cancel.is_cancelled() {
            break;
        }
        found.extend(projects_from_editor_root(root, EditorKind::VsCode));
    }
    for root in &roots.cursor {
        if cancel.is_cancelled() {
            break;
        }
        found.extend(projects_from_editor_root(root, EditorKind::Cursor));
    }
    for database in &roots.zed_dbs {
        if cancel.is_cancelled() {
            break;
        }
        let paths = read_zed_db(database);
        found.extend(projects_from_raw_paths(EditorKind::Zed, &paths));
    }
    dedup_projects(found)
}

fn discover_default_projects(cancel: &CancellationToken) -> Vec<Project> {
    discover_projects(&default_roots(), cancel)
}

fn default_roots() -> EditorRoots {
    let mut vscode = Vec::new();
    let mut cursor = Vec::new();
    let mut zed_dbs = Vec::new();
    match util::host_os() {
        util::HostOs::Macos => {
            if let Some(home) = dirs::home_dir() {
                let support = home.join("Library/Application Support");
                vscode.push(support.join("Code"));
                cursor.push(support.join("Cursor"));
                collect_sqlite_files(&support.join("Zed/db"), &mut zed_dbs);
            }
        }
        util::HostOs::Linux => {
            if let Some(config) = dirs::config_dir() {
                vscode.push(config.join("Code"));
                cursor.push(config.join("Cursor"));
            }
            if let Some(data) = dirs::data_local_dir() {
                collect_sqlite_files(&data.join("zed/db"), &mut zed_dbs);
            }
            if let Some(home) = dirs::home_dir() {
                collect_sqlite_files(&home.join(".local/share/zed/db"), &mut zed_dbs);
            }
        }
        util::HostOs::Windows => {
            if let Some(config) = dirs::config_dir() {
                vscode.push(config.join("Code"));
                cursor.push(config.join("Cursor"));
            }
            if let Some(local) = dirs::data_local_dir() {
                collect_sqlite_files(&local.join("Zed/db"), &mut zed_dbs);
            }
        }
    }
    EditorRoots {
        vscode,
        cursor,
        zed_dbs,
    }
}

fn collect_sqlite_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let direct = dir.join("db.sqlite");
    if direct.is_file() {
        out.push(direct);
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("sqlite") {
            out.push(path);
        } else if path.is_dir() {
            let nested = path.join("db.sqlite");
            if nested.is_file() {
                out.push(nested);
            }
        }
    }
}

fn projects_from_editor_root(root: &Path, editor: EditorKind) -> Vec<Project> {
    let mut raw = Vec::new();
    let storage = root.join("User/globalStorage/storage.json");
    if let Ok(text) = std::fs::read_to_string(&storage) {
        raw.extend(collect_storage_paths(&text));
    }
    let workspace_root = root.join("User/workspaceStorage");
    if let Ok(entries) = std::fs::read_dir(&workspace_root) {
        for entry in entries.flatten() {
            let file = entry.path().join("workspace.json");
            if let Ok(text) = std::fs::read_to_string(file) {
                raw.extend(collect_storage_paths(&text));
            }
        }
    }
    projects_from_raw_paths(editor, &raw)
}

pub(crate) fn collect_storage_paths(text: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    walk_storage(&value, &mut paths);
    paths
}

fn walk_storage(value: &serde_json::Value, paths: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                if is_path_key(key)
                    && let Some(path) = child.as_str()
                {
                    paths.push(path.to_owned());
                }
                walk_storage(child, paths);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                walk_storage(child, paths);
            }
        }
        _ => {}
    }
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "folderUri" | "configURI" | "configUri" | "folder" | "workspace" | "configURIPath"
    )
}

pub(crate) fn parse_zed_paths_cell(cell: &str) -> Vec<String> {
    let trimmed = cell.trim();
    if trimmed.starts_with('[')
        && let Ok(values) = serde_json::from_str::<Vec<serde_json::Value>>(trimmed)
    {
        return values
            .into_iter()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .filter(|value| !value.is_empty())
            .collect();
    }
    trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn read_zed_db(path: &Path) -> Vec<String> {
    query_zed(path, &sqlite_ro_uri(path), true)
        .unwrap_or_else(|_| query_zed(path, "", false).unwrap_or_default())
}

fn query_zed(path: &Path, uri: &str, use_uri: bool) -> anyhow::Result<Vec<String>> {
    let mut flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let target = if use_uri {
        flags |= rusqlite::OpenFlags::SQLITE_OPEN_URI;
        uri
    } else {
        path.to_str().unwrap_or("")
    };
    let connection = rusqlite::Connection::open_with_flags(target, flags)?;
    let columns = zed_columns(&connection)?;
    let column = if columns.iter().any(|name| name == "paths") {
        "paths"
    } else if columns.iter().any(|name| name == "local_paths_array") {
        "local_paths_array"
    } else {
        return Ok(Vec::new());
    };
    let mut statement = if column == "paths" {
        connection.prepare("SELECT paths FROM workspaces")?
    } else {
        connection.prepare("SELECT local_paths_array FROM workspaces")?
    };
    let rows = statement.query_map([], |row| row.get::<_, Option<String>>(0))?;
    let mut paths = Vec::new();
    for row in rows {
        if let Some(cell) = row? {
            paths.extend(parse_zed_paths_cell(&cell));
        }
    }
    Ok(paths)
}

fn zed_columns(connection: &rusqlite::Connection) -> anyhow::Result<Vec<String>> {
    let mut statement = connection.prepare("SELECT name FROM pragma_table_info('workspaces')")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut names = Vec::new();
    for row in rows {
        names.push(row?);
    }
    Ok(names)
}

fn sqlite_ro_uri(path: &Path) -> String {
    match url::Url::from_file_path(path) {
        Ok(mut url) => {
            url.set_query(Some("mode=ro&immutable=1"));
            url.to_string()
        }
        Err(_) => path.display().to_string(),
    }
}

pub(crate) fn projects_from_raw_paths(editor: EditorKind, raw_paths: &[String]) -> Vec<Project> {
    let mut projects = Vec::new();
    for raw in raw_paths {
        if let Some(path) = resolve_project_path(raw) {
            projects.push(Project { editor, path });
        }
    }
    projects
}

fn resolve_project_path(raw: &str) -> Option<PathBuf> {
    let path = file_uri_to_path(raw)?;
    let path = if path.extension().and_then(|ext| ext.to_str()) == Some("code-workspace") {
        path.parent()?.to_path_buf()
    } else {
        path
    };
    if !path.is_dir() {
        return None;
    }
    std::fs::canonicalize(&path).ok()
}

fn file_uri_to_path(raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(url) = url::Url::parse(raw)
        && url.scheme() == "file"
    {
        return url.to_file_path().ok();
    }
    if raw.starts_with('/') || raw.starts_with('~') {
        return Some(PathBuf::from(raw));
    }
    if cfg!(windows) && raw.contains(':') {
        return Some(PathBuf::from(raw));
    }
    None
}

fn dedup_projects(projects: Vec<Project>) -> Vec<Project> {
    let mut seen = std::collections::BTreeSet::new();
    let mut unique = Vec::new();
    for project in projects {
        let key = project.path.to_string_lossy().to_string();
        if seen.insert(key) {
            unique.push(project);
        }
    }
    unique
}

pub(crate) fn items_from_projects(projects: &[Project], query: &str) -> Vec<SearchItem> {
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for project in projects {
        let title = project
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| project.path.display().to_string());
        let shortened = util::shorten_path(&project.path);
        let Some(score) = scorer.score(&[title.as_str(), shortened.as_str()]) else {
            continue;
        };
        let path_text = project.path.display().to_string();
        let payload = serde_json::json!({
            "editor": project.editor.command(),
            "path": path_text,
        })
        .to_string();
        items.push(util::draft_item(ItemDraft {
            id: format!("editor-projects:{}:{path_text}", project.editor.command()),
            title,
            subtitle: shortened,
            kind: ItemKind::Directory,
            icon_key: "code".to_owned(),
            path: Some(path_text.clone()),
            preview_text: None,
            badge: Some(project.editor.badge().to_owned()),
            score,
            primary: ItemAction::ExecutePlugin {
                plugin_id: "editor-projects".to_owned(),
                action_id: "open".to_owned(),
                payload,
            },
            secondary: vec![
                util::named_with_icon(
                    "reveal",
                    "Reveal in Finder",
                    "⌘R",
                    "finder",
                    ItemAction::RevealInFinder {
                        path: path_text.clone(),
                    },
                ),
                util::named_with_icon(
                    "copy-path",
                    "Copy Path",
                    "⇧⌘C",
                    "copy",
                    ItemAction::CopyPath {
                        path: path_text.clone(),
                    },
                ),
                util::named_with_icon(
                    "open-path",
                    "Open Path",
                    "⌘O",
                    "folder",
                    ItemAction::OpenPath { path: path_text },
                ),
            ],
        }));
    }
    items
}

async fn open_in_editor(
    editor: EditorKind,
    path: &Path,
    cancel: &CancellationToken,
) -> anyhow::Result<PluginActionOutcome> {
    let command_name = editor.command();
    let path_text = path.display().to_string();
    let command = if util::find_executable(&[command_name], &[], &[]).is_some() {
        ShellCommand::new(command_name, [path_text])
    } else if cfg!(target_os = "macos") {
        ShellCommand::new(
            "open",
            [
                "-a".to_owned(),
                editor.app_name().to_owned(),
                path.display().to_string(),
            ],
        )
    } else {
        anyhow::bail!("editor `{command_name}` not found");
    };
    util::spawn_detached(&command, cancel).await?;
    Ok(util::outcome(format!("Opened in {}", editor.badge()), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "spark-editors-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn storage_json_dedups_and_drops_missing_dirs() {
        let root = temp_root("storage");
        let alpha = root.join("alpha");
        let beta = root.join("beta");
        std::fs::create_dir_all(&alpha).unwrap();
        std::fs::create_dir_all(&beta).unwrap();
        let workspace = alpha.join("app.code-workspace");
        std::fs::write(&workspace, b"{}").unwrap();
        let alpha_uri = url::Url::from_file_path(&alpha).unwrap().to_string();
        let beta_uri = url::Url::from_file_path(&beta).unwrap().to_string();
        let workspace_uri = url::Url::from_file_path(&workspace).unwrap().to_string();
        let missing_uri = "file:///definitely/missing/spark-project".to_owned();
        let storage = format!(
            r#"{{
                "backupWorkspaces": {{
                    "folders": [{{"folderUri": "{alpha_uri}"}}],
                    "workspaces": [{{"configURI": "{workspace_uri}"}}]
                }},
                "windowsState": {{
                    "lastActiveWindow": {{"folder": "{beta_uri}"}},
                    "openedWindows": [{{"folder": "{missing_uri}"}}]
                }}
            }}"#
        );
        let paths = collect_storage_paths(&storage);
        assert!(paths.len() >= 3);
        let projects = projects_from_raw_paths(EditorKind::VsCode, &paths);
        let again = projects_from_raw_paths(EditorKind::Cursor, &paths);
        let unique = dedup_projects(projects.into_iter().chain(again).collect());
        assert_eq!(unique.len(), 2);
        assert!(
            unique
                .iter()
                .all(|project| project.editor == EditorKind::VsCode)
        );
        assert!(unique.iter().any(|project| project.path.ends_with("alpha")));
        assert!(unique.iter().any(|project| project.path.ends_with("beta")));
        let items = items_from_projects(&unique, "alpha");
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].path.as_deref(),
            Some(
                unique
                    .iter()
                    .find(|project| project.path.ends_with("alpha"))
                    .unwrap()
                    .path
                    .to_str()
                    .unwrap()
            )
        );
        assert_eq!(items[0].badge.as_deref(), Some("VS Code"));
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.shortcut_hint == "⌘R")
        );
        assert!(
            items[0]
                .secondary_actions
                .iter()
                .any(|action| action.shortcut_hint == "⇧⌘C")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn zed_path_cells_accept_newlines_json_and_sqlite() {
        assert_eq!(
            parse_zed_paths_cell("/a/one\n/b/two\n"),
            vec!["/a/one".to_owned(), "/b/two".to_owned()]
        );
        assert_eq!(
            parse_zed_paths_cell(r#"["/c/three","/d/four"]"#),
            vec!["/c/three".to_owned(), "/d/four".to_owned()]
        );
        let root = temp_root("zed");
        let project = root.join("zedproj");
        std::fs::create_dir_all(&project).unwrap();
        let database = root.join("db.sqlite");
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .execute_batch(&format!(
                "CREATE TABLE workspaces (id INTEGER PRIMARY KEY, paths TEXT);
             INSERT INTO workspaces (paths) VALUES ('{path}\n/missing/nope');",
                path = project.display()
            ))
            .unwrap();
        drop(connection);
        let paths = read_zed_db(&database);
        assert!(
            paths
                .iter()
                .any(|path| path == &project.display().to_string())
        );
        let projects = projects_from_raw_paths(EditorKind::Zed, &paths);
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].editor, EditorKind::Zed);
        let _ = std::fs::remove_dir_all(root);
    }
}
