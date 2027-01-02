use std::collections::HashSet;
use std::path::{Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

use super::{ActiveContext, FrontmostAppRef};

const SELECTION_MARK: &str = "---selection---";
const WINDOW_MARK: &str = "---window---";
const DESKTOP_MARK: &str = "---desktop---";

#[cfg(target_os = "windows")]
const EXPLORER_TIMEOUT: Duration = Duration::from_millis(450);

#[cfg(target_os = "windows")]
const EXPLORER_PS_SCRIPT: &str = r#"[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$shell = New-Object -ComObject Shell.Application
$wins = @()
try { $wins = @($shell.Windows() | Where-Object { $_ -ne $null -and $_.Document -ne $null }) } catch {}
$win = $null
if ($env:SPARK_TARGET_HWND) {
  $win = $wins | Where-Object { [string]$_.HWND -eq $env:SPARK_TARGET_HWND } | Select-Object -First 1
}
if (-not $win) {
  $win = $wins | Select-Object -First 1
}
Write-Output "---selection---"
if ($win -and $win.Document) {
  try {
    foreach ($item in $win.Document.SelectedItems()) {
      if ($item -and $item.Path) { Write-Output $item.Path }
    }
  } catch {}
}
Write-Output "---window---"
if ($win) {
  try {
    if ($win.Document -and $win.Document.Folder -and $win.Document.Folder.Self -and $win.Document.Folder.Self.Path) {
      Write-Output $win.Document.Folder.Self.Path
    } elseif ($win.LocationURL) {
      Write-Output $win.LocationURL
    }
  } catch {}
}
Write-Output "---desktop---"
Write-Output ([Environment]::GetFolderPath('Desktop'))"#;

pub(super) fn resolve_explorer_hwnd_target(
    pre_summon_hwnd: Option<isize>,
    live_hwnd: impl FnOnce() -> isize,
    class_of: impl Fn(isize) -> Option<String>,
) -> (Option<isize>, bool) {
    let hwnd = pre_summon_hwnd
        .filter(|handle| *handle != 0)
        .unwrap_or_else(live_hwnd);
    let Some(class) = class_of(hwnd) else {
        return (None, false);
    };
    if matches!(class.as_str(), "CabinetWClass" | "ExploreWClass") {
        (Some(hwnd), false)
    } else if matches!(class.as_str(), "Progman" | "WorkerW") {
        (None, true)
    } else {
        (None, false)
    }
}

#[cfg(target_os = "windows")]
pub(super) fn probe_windows_explorer(app: &FrontmostAppRef) -> Option<ActiveContext> {
    let pre_hwnd = crate::SummonContext::pre_summon_hwnd_for(app)
        .map(|handle| handle as isize)
        .filter(|handle| *handle != 0);
    let (target_hwnd, is_desktop) = resolve_explorer_hwnd_target(
        pre_hwnd,
        super::win32_ffi::external_foreground_window,
        super::win32_ffi::window_class_name,
    );
    if is_desktop
        && target_hwnd.is_none()
        && let Some(desktop) = dirs::desktop_dir().filter(|dir| dir.is_dir())
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(desktop),
            Vec::new(),
        ));
    }
    let hwnd_env = target_hwnd.map(|hwnd| hwnd.to_string()).unwrap_or_default();
    let envs: &[(&str, &str)] = if hwnd_env.is_empty() {
        &[]
    } else {
        &[("SPARK_TARGET_HWND", hwnd_env.as_str())]
    };
    let args = [
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        EXPLORER_PS_SCRIPT,
    ];
    let bytes =
        super::platform::run_command_with_env("powershell.exe", &args, envs, EXPLORER_TIMEOUT)
            .or_else(|| {
                super::platform::run_command_with_env("pwsh.exe", &args, envs, EXPLORER_TIMEOUT)
            })?;
    let stdout = String::from_utf8_lossy(&bytes);
    explorer_context_from_output(&stdout, app, Path::exists, Path::is_dir)
}

#[derive(Default)]
struct ExplorerPaths {
    selection: Vec<PathBuf>,
    window: Option<PathBuf>,
    desktop: Option<PathBuf>,
}

#[derive(Clone, Copy)]
enum Section {
    None,
    Selection,
    Window,
    Desktop,
}

pub(super) fn explorer_context_from_output(
    stdout: &str,
    app: &FrontmostAppRef,
    exists: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) -> Option<ActiveContext> {
    let parsed = parse_explorer_output(stdout);
    let selected = dedup_paths(parsed.selection.into_iter().filter(|path| exists(path)));
    if let Some(first) = selected.first()
        && let Some(parent) = windows_parent_path(&first.to_string_lossy())
        && is_dir(&parent)
    {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(parent),
            selected,
        ));
    }
    if let Some(dir) = parsed.window.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(dir),
            Vec::new(),
        ));
    }
    if let Some(dir) = parsed.desktop.filter(|path| is_dir(path)) {
        return Some(super::paths::make_context(
            super::provider::FINDER_ID,
            app,
            Some(dir),
            Vec::new(),
        ));
    }
    None
}

fn parse_explorer_output(stdout: &str) -> ExplorerPaths {
    let mut section = Section::None;
    let mut paths = ExplorerPaths::default();
    for line in stdout.split(['\n', '\r']) {
        if line.is_empty() {
            continue;
        }
        let trimmed = line.trim();
        match trimmed {
            SELECTION_MARK => {
                section = Section::Selection;
                continue;
            }
            WINDOW_MARK => {
                section = Section::Window;
                continue;
            }
            DESKTOP_MARK => {
                section = Section::Desktop;
                continue;
            }
            _ => {}
        }
        let Some(path) = parse_windows_explorer_path(trimmed) else {
            continue;
        };
        match section {
            Section::Selection => paths.selection.push(path),
            Section::Window if paths.window.is_none() => paths.window = Some(path),
            Section::Desktop if paths.desktop.is_none() => paths.desktop = Some(path),
            _ => {}
        }
    }
    paths
}

pub(super) fn parse_windows_explorer_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty()
        || trimmed.starts_with("::{")
        || trimmed.starts_with("shell:")
        || super::paths::str_has_control_chars(trimmed)
    {
        return None;
    }
    if let Some(rest) = trimmed
        .strip_prefix("file:///")
        .or_else(|| trimmed.strip_prefix("FILE:///"))
    {
        let decoded = percent_decode_utf8(rest)?;
        let win = decoded.replace('/', "\\");
        return normalize_win_path(&win);
    }
    if let Some(rest) = trimmed
        .strip_prefix("file://")
        .or_else(|| trimmed.strip_prefix("FILE://"))
    {
        let decoded = percent_decode_utf8(rest)?;
        let unc = format!(r"\\{}", decoded.replace('/', "\\"));
        return normalize_win_path(&unc);
    }
    normalize_win_path(trimmed)
}

fn normalize_win_path(raw: &str) -> Option<PathBuf> {
    if super::paths::str_has_control_chars(raw) {
        return None;
    }
    let unified = raw.replace('/', "\\");
    let bytes = unified.as_bytes();
    let is_drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    let is_unc = is_valid_unc_share_path(&unified);
    if !is_drive && !is_unc {
        return None;
    }
    let cleaned = if is_drive && unified.len() == 3 {
        unified
    } else {
        unified.trim_end_matches('\\').to_owned()
    };
    if is_unc && !is_valid_unc_share_path(&cleaned) {
        return None;
    }
    (!cleaned.is_empty()).then(|| PathBuf::from(cleaned))
}

fn is_valid_unc_share_path(unified: &str) -> bool {
    let Some(rest) = unified.strip_prefix(r"\\") else {
        return false;
    };
    let Some((server, share_and_rest)) = rest.split_once('\\') else {
        return false;
    };
    let share = share_and_rest.split('\\').next().unwrap_or("");
    !server.is_empty() && !share.is_empty()
}

pub(super) fn windows_parent_path(raw: &str) -> Option<PathBuf> {
    let normalized = normalize_win_path(raw)?;
    let text = normalized.to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() == 3 && bytes[1] == b':' && bytes[2] == b'\\' {
        return None;
    }
    let idx = text.rfind('\\')?;
    if idx == 2 && bytes.get(1) == Some(&b':') {
        return Some(PathBuf::from(&text[..=2]));
    }
    let parent = &text[..idx];
    if text.starts_with(r"\\") && !is_valid_unc_share_path(parent) {
        return None;
    }
    Some(PathBuf::from(parent))
}

fn percent_decode_utf8(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16)?;
            let lo = (bytes[i + 2] as char).to_digit(16)?;
            out.push(((hi << 4) | lo) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let decoded = String::from_utf8(out).ok()?;
    (!super::paths::str_has_control_chars(&decoded)).then_some(decoded)
}

fn dedup_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for path in paths {
        if seen.insert(path.clone()) {
            out.push(path);
        }
    }
    out
}

#[cfg(test)]
#[path = "explorer_tests.rs"]
mod tests;
