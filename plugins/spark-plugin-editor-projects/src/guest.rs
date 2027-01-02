//! Read recent editor workspaces through host file and SQLite calls.

use std::path::Path;

use spark_plugin_guest::{
    ActionKind, ActionOutcome, HostApi, ItemAction, PluginInfo, QueryInput, ResultItem,
    SparkGuestPlugin, WasmHost, action_copy, action_open_with_app, action_reveal,
};

use super::parse::{
    EditorKind, Project, collect_storage_paths, dedup, parse_jetbrains_with_home, parse_zed_cell,
    projects_from_raw,
};

struct EditorProjects;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HostOs {
    Macos,
    Linux,
    Windows,
}

pub(crate) fn detect_os(raw: &str) -> HostOs {
    match raw.trim().to_ascii_lowercase().as_str() {
        "windows" | "win32" | "win" => HostOs::Windows,
        "linux" => HostOs::Linux,
        _ => HostOs::Macos,
    }
}

pub(crate) fn join_path(base: &str, rel: &str) -> String {
    let sep = if base.contains('\\') && !base.contains('/') {
        '\\'
    } else {
        '/'
    };
    let base = base.trim_end_matches(['/', '\\']);
    let rel = rel.trim_start_matches(['/', '\\']);
    if sep == '\\' {
        format!("{base}\\{}", rel.replace('/', "\\"))
    } else {
        format!("{base}/{rel}")
    }
}

pub(crate) fn vscode_family_roots(os: HostOs, home: &str) -> Vec<(String, EditorKind)> {
    let base = match os {
        HostOs::Macos => "Library/Application Support",
        HostOs::Linux => ".config",
        HostOs::Windows => "AppData/Roaming",
    };
    vec![
        (join_path(home, &format!("{base}/Code")), EditorKind::VsCode),
        (
            join_path(home, &format!("{base}/Cursor")),
            EditorKind::Cursor,
        ),
        (
            join_path(home, &format!("{base}/Windsurf")),
            EditorKind::Windsurf,
        ),
    ]
}

pub(crate) fn zed_db_paths(os: HostOs, home: &str) -> Vec<String> {
    match os {
        HostOs::Macos => vec![
            join_path(
                home,
                "Library/Application Support/Zed/db/0-stable/db.sqlite",
            ),
            join_path(home, "Library/Application Support/Zed/db/db.sqlite"),
        ],
        HostOs::Linux => vec![join_path(home, ".local/share/zed/db/0-stable/db.sqlite")],
        HostOs::Windows => vec![join_path(home, "AppData/Local/Zed/db/0-stable/db.sqlite")],
    }
}

pub(crate) fn jetbrains_base_dir(os: HostOs, home: &str) -> String {
    match os {
        HostOs::Macos => join_path(home, "Library/Application Support/JetBrains"),
        HostOs::Linux => join_path(home, ".config/JetBrains"),
        HostOs::Windows => join_path(home, "AppData/Roaming/JetBrains"),
    }
}

pub fn query_with(host: &impl HostApi, input: &QueryInput) -> Result<Vec<ResultItem>, String> {
    if host.is_canceled() {
        return Ok(Vec::new());
    }
    let context = host.get_context()?;
    let home = context.home_dir.clone().unwrap_or_else(|| "~".into());
    let os = detect_os(&context.os);
    let mut projects = Vec::new();
    for (root, editor) in vscode_family_roots(os, &home) {
        let storage = join_path(&root, "User/globalStorage/storage.json");
        if let Ok(bytes) = host.fs_read_bytes(&storage) {
            let text = String::from_utf8_lossy(&bytes);
            projects.extend(projects_from_raw(
                editor,
                &collect_storage_paths(&text),
                |path| dir_exists(host, path),
            ));
        }
    }
    for zed_db in zed_db_paths(os, &home) {
        if let Ok(rows) = host.fs_sqlite_query(&zed_db, "SELECT paths FROM workspaces", "[]") {
            projects.extend(projects_from_raw(EditorKind::Zed, &cells(&rows), |path| {
                dir_exists(host, path)
            }));
        }
    }
    collect_jetbrains(host, os, &home, &mut projects);

    let projects = dedup(projects);
    let needle = input.terms.trim().to_ascii_lowercase();
    let mut items = Vec::new();
    for project in projects {
        let path_str = project.path.display().to_string();
        let title = project_title(&path_str);
        if !needle.is_empty()
            && !title.to_ascii_lowercase().contains(&needle)
            && !path_str.to_ascii_lowercase().contains(&needle)
        {
            continue;
        }
        items.push(item(&project, &title));
    }
    Ok(items)
}

fn collect_jetbrains(host: &impl HostApi, os: HostOs, home: &str, out: &mut Vec<Project>) {
    let jb_base = jetbrains_base_dir(os, home);
    let mut candidate_files = Vec::new();
    if let Ok(entries) = host.fs_list_dir(&jb_base) {
        for entry in entries {
            if entry.is_dir {
                candidate_files.push(join_path(&entry.path, "options/recentProjects.xml"));
                candidate_files.push(join_path(&entry.path, "options/recentProjects.xml.json"));
            }
        }
    } else {
        candidate_files.push(join_path(&jb_base, "Idea/options/recentProjects.xml"));
        candidate_files.push(join_path(&jb_base, "Idea/options/recentProjects.xml.json"));
    }
    for file in candidate_files {
        if let Ok(bytes) = host.fs_read_bytes(&file) {
            let parsed = parse_jetbrains_with_home(&String::from_utf8_lossy(&bytes), Some(home));
            out.extend(projects_from_raw(EditorKind::JetBrains, &parsed, |path| {
                dir_exists(host, path)
            }));
        }
    }
}

fn project_title(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(path)
        .to_owned()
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

fn is_scope_denial(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("outside") || lower.contains("scope") || lower.contains("permission")
}

fn dir_exists(host: &impl HostApi, path: &Path) -> bool {
    match host.fs_stat(&path.display().to_string()) {
        Ok(stat) => stat.exists && stat.is_dir,
        Err(msg) => is_scope_denial(&msg),
    }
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
