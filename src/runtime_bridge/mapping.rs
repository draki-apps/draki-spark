use std::path::Path;

use anyhow::Context;
use draki_runtime::WindowCommand;
use spark_core::{ItemAction, ItemControl, PluginHotkeyBinding, SearchItem};
use spark_plugin_host::WasmPluginHost;

use super::runtime::APP_HANDLE;
use super::types::*;

pub(in crate::runtime_bridge) fn action_type(action: &ItemAction) -> &'static str {
    match action {
        ItemAction::OpenUrl { .. } => "open_url",
        ItemAction::OpenPath { .. } => "open_path",
        ItemAction::OpenWithApp { .. } => "open_with_app",
        ItemAction::RevealInFinder { .. } => "reveal",
        ItemAction::CopyText { .. } => "copy_text",
        ItemAction::CopyPath { .. } => "copy_path",
        ItemAction::PasteText { .. } => "paste_text",
        ItemAction::CompleteQuery { .. } => "complete_query",
        ItemAction::RunSystemCommand { .. } => "run_system",
        ItemAction::ExecutePlugin { .. } => "execute_plugin",
        ItemAction::RequestOsPermission { .. } => "request_os_permission",
    }
}

/// Toast and launcher behavior for [`ItemAction::RequestOsPermission`].
pub(in crate::runtime_bridge) struct PermissionRequestPlan {
    pub(in crate::runtime_bridge) close_launcher: bool,
    pub(in crate::runtime_bridge) refresh_results: bool,
    pub(in crate::runtime_bridge) toast: String,
}

pub(in crate::runtime_bridge) fn plan_os_permission_request(
    permission_id: &str,
    opened: Result<(), String>,
    zh: bool,
) -> PermissionRequestPlan {
    let refresh_results = opened.is_ok();
    let toast = match opened {
        Ok(()) => permission_opened_toast(permission_id, zh),
        Err(err) if zh => format!("无法打开权限设置：{err}"),
        Err(err) => format!("Could not open System Settings: {err}"),
    };
    PermissionRequestPlan {
        close_launcher: false,
        refresh_results,
        toast,
    }
}
pub(in crate::runtime_bridge) fn permission_opened_toast(permission_id: &str, zh: bool) -> String {
    let key = permission_id.trim().to_ascii_lowercase();
    let (en, cn) = match key.as_str() {
        "accessibility" => ("Accessibility", "辅助功能"),
        "automation" => ("Automation", "自动化"),
        "full_disk_access" => ("Full Disk Access", "完全磁盘访问权限"),
        "screen_recording" => ("Screen Recording", "屏幕录制"),
        other => (other, other),
    };
    if zh {
        format!("已打开「{cn}」权限设置")
    } else {
        format!("Opened System Settings for {en}")
    }
}
pub(in crate::runtime_bridge) fn copy_toast(
    named_id: Option<&str>,
    text: &str,
    path_style: bool,
) -> String {
    match named_id {
        Some("copy-path") => format!("Copied path: {text}"),
        Some("copy-absolute-path") => format!("Copied absolute path: {text}"),
        Some("copy-name") => format!("Copied filename: {text}"),
        _ if path_style => format!("Copied path: {text}"),
        _ => "Copied".to_string(),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::runtime_bridge) struct OpenWithArgv {
    pub(in crate::runtime_bridge) program: String,
    pub(in crate::runtime_bridge) args: Vec<String>,
}
pub(in crate::runtime_bridge) struct AppLaunchEnv<'a, P, Q> {
    pub(in crate::runtime_bridge) os: &'a str,
    pub(in crate::runtime_bridge) local_app_data: Option<&'a str>,
    pub(in crate::runtime_bridge) program_files: Option<&'a str>,
    pub(in crate::runtime_bridge) file_exists: P,
    pub(in crate::runtime_bridge) in_path: Q,
}
fn win_join(base: &str, rel: &str) -> String {
    let sep = if base.contains('/') && !base.contains('\\') {
        "/"
    } else {
        "\\"
    };
    format!(
        "{}{sep}{}",
        base.trim_end_matches(['/', '\\']),
        rel.trim_start_matches(['/', '\\'])
            .replace(['/', '\\'], sep)
    )
}
fn resolve_linux_editor(app: &str, in_path: &impl Fn(&str) -> bool) -> String {
    match app.to_ascii_lowercase().as_str() {
        "visual studio code" => "code".to_string(),
        "cursor" => "cursor".to_string(),
        "windsurf" => "windsurf".to_string(),
        "zed" if in_path("zed") => "zed".to_string(),
        "zed" if in_path("zeditor") => "zeditor".to_string(),
        "zed" => "zed".to_string(),
        "intellij idea" => "idea".to_string(),
        _ => app.to_string(),
    }
}
fn resolve_windows_editor<P, Q>(app: &str, env: &AppLaunchEnv<'_, P, Q>) -> String
where
    P: Fn(&str) -> bool,
    Q: Fn(&str) -> bool,
{
    let (local_rels, pf_rel, fallback) = match app.to_ascii_lowercase().as_str() {
        "visual studio code" => (
            r"Programs\Microsoft VS Code\Code.exe",
            r"Microsoft VS Code\Code.exe",
            "code.cmd",
        ),
        "cursor" => (
            r"Programs\cursor\Cursor.exe|Programs\Cursor\Cursor.exe|cursor\Cursor.exe",
            r"Cursor\Cursor.exe",
            "cursor.cmd",
        ),
        "windsurf" => (
            r"Programs\Windsurf\Windsurf.exe",
            r"Windsurf\Windsurf.exe",
            "Windsurf.exe",
        ),
        "zed" => (r"Programs\Zed\Zed.exe", r"Zed\Zed.exe", "Zed.exe"),
        "intellij idea" => (
            r"Programs\IntelliJ IDEA Ultimate\bin\idea64.exe|Programs\IntelliJ IDEA Community Edition\bin\idea64.exe|Programs\IntelliJ IDEA\bin\idea64.exe|JetBrains\Toolbox\scripts\idea.cmd",
            r"JetBrains\IntelliJ IDEA\bin\idea64.exe",
            "idea.cmd",
        ),
        _ => return app.to_string(),
    };
    for (root, rels) in [
        (env.local_app_data, local_rels),
        (env.program_files, pf_rel),
    ] {
        if let Some(base) = root.map(str::trim).filter(|dir| !dir.is_empty())
            && let Some(hit) = rels
                .split('|')
                .map(|r| win_join(base, r))
                .find(|p| (env.file_exists)(p))
        {
            return hit;
        }
    }
    let exe_bin = pf_rel.rsplit('\\').next().unwrap_or(fallback);
    [exe_bin, fallback]
        .into_iter()
        .find(|bin| (env.in_path)(bin))
        .unwrap_or(fallback)
        .to_string()
}
pub(in crate::runtime_bridge) fn open_with_app_argv_with<P, Q>(
    app: &str,
    path: &str,
    env: &AppLaunchEnv<'_, P, Q>,
) -> OpenWithArgv
where
    P: Fn(&str) -> bool,
    Q: Fn(&str) -> bool,
{
    let (app, path) = (app.trim(), path.trim());
    let vec_of = |xs: &[&str]| xs.iter().map(|s| (*s).to_owned()).collect();
    match env.os {
        "macos" => {
            let is_app = Path::new(app)
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"));
            if app.contains('/') && !is_app {
                return OpenWithArgv {
                    program: app.to_owned(),
                    args: vec_of(&[path]),
                };
            }
            OpenWithArgv {
                program: "/usr/bin/open".to_owned(),
                args: vec_of(&["-a", app, "--", path]),
            }
        }
        "linux" => OpenWithArgv {
            program: resolve_linux_editor(app, &env.in_path),
            args: vec_of(&["--", path]),
        },
        "windows" => OpenWithArgv {
            program: resolve_windows_editor(app, env),
            args: vec_of(&[path]),
        },
        _ => OpenWithArgv {
            program: app.to_owned(),
            args: vec_of(&[path]),
        },
    }
}
fn program_in_system_path(bin: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join(bin).is_file()))
}
pub(in crate::runtime_bridge) fn open_with_app_argv(app: &str, path: &str) -> OpenWithArgv {
    let local = std::env::var("LOCALAPPDATA").ok();
    let pf = std::env::var("ProgramFiles")
        .or_else(|_| std::env::var("ProgramW6432"))
        .ok();
    open_with_app_argv_with(
        app,
        path,
        &AppLaunchEnv {
            os: std::env::consts::OS,
            local_app_data: local.as_deref(),
            program_files: pf.as_deref(),
            file_exists: |candidate: &str| Path::new(candidate).is_file(),
            in_path: program_in_system_path,
        },
    )
}
pub(in crate::runtime_bridge) fn open_with_app(app: &str, path: &str) -> anyhow::Result<()> {
    if app.trim().is_empty() || path.trim().is_empty() {
        anyhow::bail!("missing app or path");
    }
    let argv = open_with_app_argv(app, path);
    let mut command = std::process::Command::new(&argv.program);
    command
        .args(&argv.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
        .spawn()
        .with_context(|| format!("launch {}", argv.program))?;
    Ok(())
}
pub(in crate::runtime_bridge) fn restarts_dock_or_finder(
    plugin_id: &str,
    action_id: &str,
    payload: &str,
) -> bool {
    let match_target = |s: &str| s.starts_with("dock") || s.starts_with("finder");
    let direct = action_id.strip_prefix("direct:").is_some_and(match_target);
    plugin_id == "os-system" && (match_target(payload) || direct)
}
pub(in crate::runtime_bridge) fn refocus_launcher() {
    if let Some(handle) = APP_HANDLE.get() {
        let _ = handle.window(WindowCommand::Focus);
    }
}
pub(in crate::runtime_bridge) fn secondary_tooltip(label: &str, slot: usize, hint: &str) -> String {
    let (alt, hint) = (format!("⌥{}", slot + 1), hint.trim());
    if hint.is_empty() {
        format!("{label} · {alt}")
    } else {
        format!("{label} · {alt} · {hint}")
    }
}
pub(in crate::runtime_bridge) fn map_secondary_actions(
    actions: &[spark_core::NamedAction],
) -> Vec<SecondaryActionSnapshot> {
    actions
        .iter()
        .take(5)
        .enumerate()
        .map(|(slot, a)| {
            let icon_key = a.icon_key.clone().unwrap_or_default();
            let icon_path = if icon_key.is_empty() {
                String::new()
            } else {
                crate::app_icons::resolve_action_icon_path(&icon_key)
            };
            SecondaryActionSnapshot {
                id: a.id.clone(),
                label: a.label.clone(),
                shortcut_hint: a.shortcut_hint.clone(),
                icon_path,
                tooltip: secondary_tooltip(&a.label, slot, &a.shortcut_hint),
                icon_key,
            }
        })
        .collect()
}
pub(in crate::runtime_bridge) fn map_control(
    control: Option<ItemControl>,
) -> (String, bool, String, Vec<ControlChoiceSnapshot>) {
    match control {
        Some(ItemControl::Toggle { checked, .. }) => ("toggle".into(), checked, "".into(), vec![]),
        Some(ItemControl::Choices { selected, options }) => {
            let mapped = options
                .into_iter()
                .map(|c| ControlChoiceSnapshot {
                    value: c.value,
                    label: c.label,
                })
                .collect();
            ("choices".into(), false, selected, mapped)
        }
        None => ("".into(), false, "".into(), vec![]),
    }
}
pub(in crate::runtime_bridge) fn should_resolve_item_icon(kind: &str, path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    let is_app_bundle = path
        .as_bytes()
        .get(path.len().wrapping_sub(4)..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(b".app"));
    kind == "app" || kind == "setting" || is_app_bundle
}
pub(in crate::runtime_bridge) fn map_item(item: SearchItem) -> SnapshotItem {
    let kind = item.kind.as_str().to_string();
    let icon_key = if item.icon_key.is_empty() {
        kind.clone()
    } else {
        item.icon_key
    };
    let path = item.path.unwrap_or_default();
    let icon_path = if should_resolve_item_icon(&kind, &path) {
        crate::app_icons::cached_app_icon(&path)
    } else {
        String::new()
    };
    let has_action = |pred: fn(&ItemAction) -> bool| {
        pred(&item.primary_action) || item.secondary_actions.iter().any(|a| pred(&a.action))
    };
    let can_reveal = has_action(|a| matches!(a, ItemAction::RevealInFinder { .. }));
    let can_copy_path = has_action(|a| matches!(a, ItemAction::CopyPath { .. }));
    let (control_kind, control_checked, control_value, control_options) = map_control(item.control);
    SnapshotItem {
        id: item.id,
        title: item.title,
        subtitle: item.subtitle,
        kind,
        icon_key,
        icon_path,
        badge: item.badge.unwrap_or_default(),
        path,
        preview_text: item.preview_text.unwrap_or_default(),
        autocomplete: item.autocomplete.unwrap_or_default(),
        primary_action: action_type(&item.primary_action).to_string(),
        can_reveal,
        can_copy_path,
        secondary_actions: map_secondary_actions(&item.secondary_actions),
        control_kind,
        control_checked,
        control_value,
        control_options,
    }
}
pub(in crate::runtime_bridge) fn map_browser_source(
    card: spark_cap_browser::BrowserSourceCard,
) -> BrowserSourceCard {
    let spark_cap_browser::BrowserSourceCard { id, name, enabled } = card;
    BrowserSourceCard { id, name, enabled }
}
pub(in crate::runtime_bridge) fn map_snippet(entry: spark_core::SnippetEntry) -> SnippetCard {
    SnippetCard {
        id: entry.id,
        name: entry.name,
        keywords: entry.keywords,
        body: entry.body,
    }
}
pub(in crate::runtime_bridge) fn map_hotkey_card(
    binding: &PluginHotkeyBinding,
) -> PluginHotkeyCard {
    PluginHotkeyCard {
        plugin_id: binding.plugin_id.clone(),
        label: binding.label.clone(),
        trigger: binding.trigger.clone(),
        shortcut: binding.shortcut.clone(),
        enabled: binding.enabled,
    }
}
pub(in crate::runtime_bridge) fn github_plugin_id(host: &WasmPluginHost) -> String {
    host.loaded_manifests()
        .into_iter()
        .find(|m| {
            m.trigger.eq_ignore_ascii_case("gh")
                || [m.id.as_str(), m.name.as_str()]
                    .iter()
                    .any(|s| s.to_ascii_lowercase().contains("github"))
        })
        .map_or_else(|| "github".into(), |m| m.id)
}
