//! Read recent editor workspaces through host file and SQLite calls.

use std::path::Path;

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_copy, action_open_with_app, action_reveal,
};

use super::parse::{
    EditorKind, Project, collect_storage_paths, dedup, parse_jetbrains, parse_zed_cell,
    projects_from_raw,
};

struct EditorProjects;

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let home = context.home_dir.clone().unwrap_or_else(|| "~".into());
    let roots = [
        (
            format!("{home}/Library/Application Support/Code"),
            EditorKind::VsCode,
        ),
        (
            format!("{home}/Library/Application Support/Cursor"),
            EditorKind::Cursor,
        ),
        (
            format!("{home}/Library/Application Support/Windsurf"),
            EditorKind::Windsurf,
        ),
        (format!("{home}/.config/Code"), EditorKind::VsCode),
        (format!("{home}/.config/Cursor"), EditorKind::Cursor),
        (format!("{home}/.config/Windsurf"), EditorKind::Windsurf),
    ];
    let mut projects = Vec::new();
    for (root, editor) in roots {
        let storage = format!("{root}/User/globalStorage/storage.json");
        if let Ok(bytes) = host.fs_read_bytes(&storage) {
            let text = String::from_utf8_lossy(&bytes);
            projects.extend(projects_from_raw(
                editor,
                &collect_storage_paths(&text),
                |path| dir_exists(host, path),
            ));
        }
    }
    let zed = format!("{home}/Library/Application Support/Zed/db/db.sqlite");
    if let Ok(rows) = host.fs_sqlite_query(&zed, "SELECT paths FROM workspaces", "[]") {
        projects.extend(projects_from_raw(EditorKind::Zed, &cells(&rows), |path| {
            dir_exists(host, path)
        }));
    }
    let idea = format!(
        "{home}/Library/Application Support/JetBrains/Idea/options/recentProjects.xml.json"
    );
    if let Ok(bytes) = host.fs_read_bytes(&idea) {
        projects.extend(projects_from_raw(
            EditorKind::JetBrains,
            &parse_jetbrains(&String::from_utf8_lossy(&bytes)),
            |path| dir_exists(host, path),
        ));
    }
    let projects = dedup(projects);
    let needle = input.terms.trim().to_ascii_lowercase();
    let mut items = Vec::new();
    for project in projects {
        let title = project
            .path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| project.path.display().to_string());
        if !needle.is_empty()
            && !title.to_ascii_lowercase().contains(&needle)
            && !project
                .path
                .display()
                .to_string()
                .to_ascii_lowercase()
                .contains(&needle)
        {
            continue;
        }
        items.push(item(&project, &title));
    }
    Ok(items)
}

fn item(project: &Project, title: &str) -> ResultItem {
    let path = project.path.display().to_string();
    ResultItem {
        id: format!("editor-projects:{}:{path}", project.editor.badge()),
        title: title.into(),
        subtitle: path.clone(),
        icon_key: "code".into(),
        badge: Some(project.editor.badge().into()),
        path: Some(path.clone()),
        preview_text: None,
        autocomplete: None,
        score: 100,
        primary_action: action_open_with_app("open", &path, project.editor.app_name()),
        secondary_actions: vec![
            action_reveal("reveal", &path),
            action_copy("copy-path", &path),
            ItemAction {
                id: "open-path".into(),
                label: "Open Path".into(),
                shortcut_hint: "⌘O".into(),
                icon_key: Some("folder".into()),
                kind: ActionKind::OpenPath,
                target: path,
                app_name: None,
            },
        ],
        control: None,
    }
}

fn cells(rows_json: &str) -> Vec<String> {
    let Ok(rows) = serde_json::from_str::<Vec<Vec<String>>>(rows_json) else {
        return Vec::new();
    };
    rows.into_iter()
        .flatten()
        .flat_map(|cell| parse_zed_cell(&cell))
        .collect()
}

fn dir_exists(host: &impl HostApi, path: &Path) -> bool {
    host.fs_stat(&path.display().to_string())
        .is_ok_and(|stat| stat.exists && stat.is_dir)
}

pub fn execute_with(
    _host: &impl HostApi,
    action_id: &str,
    _payload: &str,
) -> Result<ActionOutcome, String> {
    Err(format!("unsupported editor action `{action_id}`"))
}

impl SparkGuestPlugin for EditorProjects {
    fn info() -> PluginInfo {
        PluginInfo {
            id: "editor-projects".into(),
            name: "Editor Projects".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Open recent VS Code, Cursor, Windsurf, Zed, and JetBrains projects"
                .into(),
            default_trigger: "proj".into(),
            icon_key: "code".into(),
            accent_hex: "#32D74B".into(),
            placeholder: "Search projects".into(),
        }
    }
    fn query(input: QueryInput) -> Result<Vec<ResultItem>, String> {
        query_with(&WasmHost, &input)
    }
    fn execute(action_id: String, payload: String) -> Result<ActionOutcome, String> {
        execute_with(&WasmHost, &action_id, &payload)
    }
}

spark_plugin_guest::export_spark_plugin!(EditorProjects);
